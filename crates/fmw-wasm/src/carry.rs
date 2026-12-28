//! What a Fast render leaves for the High render of the same tile (#400).
//!
//! The app draws a Fast picture, then a High one over it, and the pool hands a
//! worker the same tile both times. High works out again most of what Fast
//! did, so Fast leaves two things here:
//!
//! - **the raw tiles** it resolved and the values its entity generator read
//!   there (`KeptTiles`). They depend on the surface and the tile alone.
//! - **the entity queue of each chunk**. A queue also reads the CORRECTED
//!   tiles, and High corrects a wider area, so a few can differ. Fast notes
//!   which tiles each chunk's queue read, and High takes the queue only if
//!   every one of them is the same in its own area.
//!
//! **The key is the whole request**, byte for byte, with only the accuracy word
//! blanked. A field added to the ABI later is part of the key without anyone
//! remembering to add it. Any other request finds nothing and evaluates.
//!
//! **The state of several tiles, all of one picture.** A pool of 1 to 3 workers
//! draws more tiles than it has workers, so a worker does two to four Fast
//! tiles before the first High one. A render of any other picture, or a
//! refused request, drops everything held; a High render frees what it used;
//! and what is held never passes `HELD_BYTES_MAX`, the oldest going first.

use crate::abi::{tile_fields, Accuracy, ACCURACY_OFFSET};
use core::any::Any;
use core::cell::{Cell, RefCell};
use fmw_noise::placement::generate::Queued;
use fmw_noise::tiles::kept::KeptTiles;

/// The most a worker holds between renders. A worker's memory never shrinks,
/// so this bounds what a small machine pays for the whole visit.
const HELD_BYTES_MAX: usize = 96 << 20;

/// What one Fast render left, or nothing.
#[derive(Default)]
pub struct Left {
    key: Vec<u8>,
    bytes: usize,
    kept: Option<Box<dyn Any>>,
    queues: Option<Box<dyn Any>>,
}

thread_local! {
    /// What earlier Fast renders of one picture left, oldest first.
    static HELD: RefCell<Vec<Left>> = const { RefCell::new(Vec::new()) };
    /// How many renders have taken a tile over. Only tests read it.
    static TAKEN_OVER: Cell<u32> = const { Cell::new(0) };
}

/// `request` with the accuracy word blanked.
fn key(request: &[u8]) -> Vec<u8> {
    let mut k = request.to_vec();
    k[ACCURACY_OFFSET..ACCURACY_OFFSET + 4].fill(0);
    k
}

/// Whether two keys are tiles of one picture: the same but for the fields that
/// say which tile. This decides only what is worth holding, never what a
/// render takes over.
fn same_picture(a: &[u8], b: &[u8]) -> bool {
    let blank = |k: &[u8]| {
        let mut k = k.to_vec();
        for field in tile_fields(&k) {
            k[field].fill(0);
        }
        k
    };
    blank(a) == blank(b)
}

/// A rectangle of corrected tiles, row-major from `(ox, oy)`, `aw` wide.
#[derive(Clone, Copy)]
pub struct Area<'a, T> {
    pub tiles: &'a [T],
    pub ox: i64,
    pub oy: i64,
    pub aw: i64,
}

impl<T: Copy> Area<'_, T> {
    /// The tile at `(tx, ty)`; `None` outside the rectangle.
    #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
    pub fn at(&self, tx: i64, ty: i64) -> Option<T> {
        ((self.ox..self.ox + self.aw).contains(&tx) && ty >= self.oy)
            .then(|| {
                self.tiles
                    .get(((ty - self.oy) * self.aw + (tx - self.ox)) as usize)
            })
            .flatten()
            .copied()
    }
}

/// The tiles one chunk's queue read, as a box: `[x0, x1, y0, y1]`, inclusive.
type Reads = [i64; 4];
const NO_READS: Reads = [i64::MAX, i64::MIN, i64::MAX, i64::MIN];

struct Queues<T> {
    tiles: Vec<T>,
    ox: i64,
    oy: i64,
    aw: i64,
    chunks: Vec<((i64, i64), Reads, Vec<Queued>)>,
}

impl<T: Copy + PartialEq> Queues<T> {
    fn bytes(&self) -> usize {
        let queued: usize = self.chunks.iter().map(|(_, _, q)| q.capacity()).sum();
        size_of_val(&*self.tiles) + size_of_val(&*self.chunks) + queued * size_of::<Queued>()
    }

    /// `chunk`'s queue, if every tile it read is inside this area and the same
    /// in `now`. A read outside this area gave `None`, and `now` may hold a
    /// tile there, so it rules the queue out.
    fn reusable(&self, chunk: (i64, i64), now: &Area<'_, T>) -> Option<&Vec<Queued>> {
        let then = Area {
            tiles: &self.tiles,
            ox: self.ox,
            oy: self.oy,
            aw: self.aw,
        };
        let (_, [x0, x1, y0, y1], queue) = self.chunks.iter().find(|(c, _, _)| *c == chunk)?;
        (*y0..=*y1)
            .all(|y| {
                (*x0..=*x1).all(|x| {
                    let t = then.at(x, y);
                    t.is_some() && t == now.at(x, y)
                })
            })
            .then_some(queue)
    }
}

/// Hand over everything held, and hold nothing. Every render calls this before
/// it looks at its request, so a refused request frees the state too.
pub fn take_held() -> Vec<Left> {
    HELD.take()
}

/// How many tiles are held, for the tests that draw through the module.
pub fn held_tiles() -> usize {
    HELD.with_borrow(Vec::len)
}

/// How many renders have taken a Fast tile over, for the same tests.
pub fn tiles_taken_over() -> u32 {
    TAKEN_OVER.get()
}

/// What one render takes over, and what it leaves.
pub struct Carry {
    earlier: Left,
    /// What this render leaves; `None` for High, whose work nothing reads
    /// afterwards.
    leaving: Option<Left>,
    /// The other tiles of this picture, for renders still to come.
    others: Vec<Left>,
}

impl Carry {
    /// Take over this tile's part of `held` if this is the High render of a
    /// request that left one. `request` must have decoded.
    pub fn new(mut held: Vec<Left>, request: &[u8], accuracy: Accuracy) -> Self {
        let key = key(request);
        if held.first().is_some_and(|l| !same_picture(&l.key, &key)) {
            held.clear();
        }
        let this = held.iter().position(|l| l.key == key);
        let earlier = this.map(|i| held.remove(i)).unwrap_or_default();
        match accuracy {
            Accuracy::Fast => Self {
                earlier: Left::default(),
                leaving: Some(Left {
                    key,
                    ..Left::default()
                }),
                others: held,
            },
            Accuracy::High => Self {
                earlier,
                leaving: None,
                others: held,
            },
        }
    }

    /// Fill `kept` with what the Fast render of this request resolved. `None`,
    /// a window too large to keep, leaves nothing either.
    pub fn start<V: Copy + 'static>(&mut self, kept: Option<&mut KeptTiles<V>>) {
        if kept.is_none() {
            self.leaving = None;
        }
        let earlier = self.earlier.kept.take();
        if let (Some(k), Some(e)) = (kept, earlier.and_then(|e| e.downcast().ok())) {
            k.start_from(&e);
            TAKEN_OVER.set(TAKEN_OVER.get() + 1);
        }
    }

    /// Leave `kept` for the High render that may follow, if this is a Fast one.
    pub fn leave<V: Copy + 'static>(&mut self, kept: Option<KeptTiles<V>>) {
        if let (Some(l), Some(k)) = (&mut self.leaving, kept) {
            l.bytes += k.bytes();
            l.kept = Some(Box::new(k));
        }
    }

    /// Each chunk's queue on the tiles of `area`, in the order given: the one
    /// Fast left if it still holds, or `queue(tiles, chunk)`.
    pub fn queue_chunks<T: Copy + PartialEq + 'static>(
        &mut self,
        area: Area<'_, T>,
        chunks: &[(i64, i64)],
        mut queue: impl FnMut(&dyn Fn(i64, i64) -> Option<T>, (i64, i64)) -> Vec<Queued>,
    ) -> Vec<Vec<Queued>> {
        let Some(leaving) = &mut self.leaving else {
            let earlier: Option<Box<Queues<T>>> =
                self.earlier.queues.take().and_then(|q| q.downcast().ok());
            let at = |x, y| area.at(x, y);
            return chunks
                .iter()
                .map(|&c| {
                    earlier
                        .as_ref()
                        .and_then(|e| e.reusable(c, &area).cloned())
                        .unwrap_or_else(|| queue(&at, c))
                })
                .collect();
        };
        let mut noted = Vec::with_capacity(chunks.len());
        let mut queues = Vec::with_capacity(chunks.len());
        for &c in chunks {
            let reads = Cell::new(NO_READS);
            let at = |x: i64, y: i64| {
                let [x0, x1, y0, y1] = reads.get();
                reads.set([x0.min(x), x1.max(x), y0.min(y), y1.max(y)]);
                area.at(x, y)
            };
            let q = queue(&at, c);
            // The copy is what is held: it has no spare capacity.
            noted.push((c, reads.get(), q.clone()));
            queues.push(q);
        }
        let noted = Queues {
            tiles: area.tiles.to_vec(),
            ox: area.ox,
            oy: area.oy,
            aw: area.aw,
            chunks: noted,
        };
        leaving.bytes += noted.bytes();
        leaving.queues = Some(Box::new(noted));
        queues
    }
}

/// A finished render hands on what it leaves, and the other tiles. One that
/// kept nothing (a view or a zoom with no real-surface entities) leaves
/// nothing.
impl Drop for Carry {
    fn drop(&mut self) {
        let mut held = core::mem::take(&mut self.others);
        held.extend(self.leaving.take().filter(|l| l.kept.is_some()));
        while held.iter().map(|l| l.bytes).sum::<usize>() > HELD_BYTES_MAX {
            held.remove(0);
        }
        HELD.set(held);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::abi::Status;

    const CHUNK: (i64, i64) = (0, 0);

    /// Any bytes: only the planet code is read, and this one has no boxes.
    fn request() -> Vec<u8> {
        (0..200u8).collect()
    }

    fn queued(proto: usize) -> Vec<Queued> {
        vec![Queued { proto, x: 1, y: 2 }]
    }

    /// Do what a Fast render of `request` does: resolve tile (3, 4) of chunk
    /// (0, 0) and queue the chunk, reading tiles (0, 0) to (reach, 0).
    fn fast(request: &[u8], tiles: &[u8], reach: i64) {
        let mut carry = Carry::new(take_held(), request, Accuracy::Fast);
        let mut kept = KeptTiles::new((0, 0), (0, 0));
        carry.start(Some(&mut kept));
        kept.read(3, 4, || (7, Some(1.5f32)));
        carry.queue_chunks(area(tiles), &[CHUNK], |at, _| {
            for x in 0..=reach {
                at(x, 0);
            }
            queued(1)
        });
        carry.leave(Some(kept));
    }

    fn area(tiles: &[u8]) -> Area<'_, u8> {
        Area {
            tiles,
            ox: 0,
            oy: 0,
            aw: 32,
        }
    }

    /// What a High render of `request` takes over: whether the tile, and
    /// whether the queue.
    fn high(request: &[u8], tiles: &[u8]) -> (bool, bool) {
        let mut carry = Carry::new(take_held(), request, Accuracy::High);
        let mut kept = KeptTiles::<f32>::new((-1, 1), (-1, 1));
        carry.start(Some(&mut kept));
        let mut evaluated = false;
        kept.read(3, 4, || {
            evaluated = true;
            (7, Some(1.5))
        });
        let q = carry.queue_chunks(area(tiles), &[CHUNK], |_, _| queued(2));
        carry.leave(Some(kept));
        (!evaluated, q == [queued(1)])
    }

    const TILES: [u8; 1024] = [5; 1024];

    #[test]
    fn high_takes_over_what_fast_left_once() {
        fast(&request(), &TILES, 31);
        assert_eq!(high(&request(), &TILES), (true, true));
        assert_eq!(high(&request(), &TILES), (false, false), "it was freed");
    }

    /// Every byte of the request, so every field it has or will have. The
    /// accuracy word is the one difference between the two passes.
    #[test]
    fn a_request_that_differs_in_any_byte_takes_nothing() {
        for i in 0..request().len() {
            let mut other = request();
            other[i] ^= 1;
            let is_accuracy = (ACCURACY_OFFSET..ACCURACY_OFFSET + 4).contains(&i);
            fast(&request(), &TILES, 31);
            assert_eq!(high(&other, &TILES), (is_accuracy, is_accuracy), "byte {i}");
        }
        let longer = [request(), vec![0]].concat();
        fast(&request(), &TILES, 31);
        assert_eq!(high(&longer, &TILES), (false, false));
    }

    /// Request `n` of one picture: another tile, so another size field.
    fn tile(n: u8) -> Vec<u8> {
        let mut r = request();
        r[20] = n;
        r
    }

    /// The pool draws every Fast tile before the first High one, so a worker
    /// with several tiles needs them all, in any order.
    #[test]
    fn the_tiles_of_one_picture_are_held_together() {
        for n in 0..4 {
            fast(&tile(n), &TILES, 31);
        }
        assert_eq!(held_tiles(), 4);
        for (n, left) in [(2, 3), (0, 2), (3, 1), (1, 0)] {
            assert_eq!(high(&tile(n), &TILES), (true, true), "tile {n}");
            assert_eq!(held_tiles(), left);
        }
    }

    /// A High tile another worker drew the Fast one of takes nothing, and
    /// leaves the rest alone.
    #[test]
    fn a_tile_that_is_not_held_leaves_the_others() {
        fast(&tile(0), &TILES, 31);
        assert_eq!(high(&tile(1), &TILES), (false, false));
        assert_eq!(high(&tile(0), &TILES), (true, true));
    }

    /// The same picture asked for again, after a High pass that was given up.
    #[test]
    fn a_tile_is_held_once() {
        for n in [0, 1, 0, 1, 1] {
            fast(&tile(n), &TILES, 31);
        }
        assert_eq!(held_tiles(), 2);
    }

    /// The cap, with tiles of 40 MiB each: the oldest goes first, and a tile
    /// over the cap on its own is not held at all.
    #[test]
    fn what_is_held_stays_under_the_cap() {
        type Big = [u8; 1023];
        let leave = |n, chunks: i32| {
            let mut carry = Carry::new(take_held(), &tile(n), Accuracy::Fast);
            carry.leave(Some(KeptTiles::<Big>::new((1, chunks), (0, 0))));
        };
        let keys = || HELD.with_borrow(|h| h.iter().map(|l| l.key[20]).collect::<Vec<_>>());
        for (n, held) in [
            (0, vec![0]),
            (1, vec![0, 1]),
            (2, vec![1, 2]),
            (3, vec![2, 3]),
        ] {
            leave(n, 40);
            assert_eq!(keys(), held);
            let bytes: usize = HELD.with_borrow(|h| h.iter().map(|l| l.bytes).sum());
            assert!(
                (80 << 20..=HELD_BYTES_MAX).contains(&bytes) || n == 0,
                "{bytes}"
            );
        }
        leave(4, 97);
        assert_eq!(keys(), [0u8; 0]);
    }

    /// The queues count towards the cap too.
    #[test]
    fn a_tiles_size_counts_its_queues() {
        fast(&request(), &TILES, 31);
        let kept = KeptTiles::<f32>::new((0, 0), (0, 0)).bytes();
        let bytes = HELD.with_borrow(|h| h[0].bytes);
        assert!(bytes >= kept + TILES.len() + size_of::<Queued>(), "{bytes}");
    }

    /// The generator's own queue has room to spare. What is held has not, or
    /// the cap would count less than the memory it takes.
    #[test]
    fn a_held_queue_has_no_spare_capacity() {
        let mut carry = Carry::new(take_held(), &request(), Accuracy::Fast);
        carry.queue_chunks(area(&TILES), &[CHUNK], |_, _| {
            let mut q = Vec::with_capacity(1000);
            q.extend(queued(1));
            q
        });
        let left = carry.leaving.take().expect("a Fast render leaves");
        let queues = left.queues.and_then(|q| q.downcast::<Queues<u8>>().ok());
        assert_eq!(queues.expect("its queues").chunks[0].2.capacity(), 1);
        assert!(left.bytes < 1000 * size_of::<Queued>(), "{}", left.bytes);
    }

    /// Another picture frees what was held, whether it leaves anything or not.
    #[test]
    fn another_picture_replaces_or_empties_what_is_held() {
        let mut other = request();
        other[0] ^= 1;
        fast(&tile(0), &TILES, 31);
        fast(&tile(1), &TILES, 31);
        fast(&other, &TILES, 31);
        assert_eq!(held_tiles(), 1);
        assert_eq!(high(&request(), &TILES), (false, false));

        fast(&request(), &TILES, 31);
        drop(Carry::new(take_held(), &other, Accuracy::Fast));
        assert_eq!(held_tiles(), 0);
        assert_eq!(high(&request(), &TILES), (false, false));
    }

    /// A refused request, here one too short to decode, frees the state.
    #[test]
    fn a_refused_request_frees_everything() {
        fast(&request(), &TILES, 31);
        assert_ne!(crate::render::render(&[0; 8], &mut []), Status::Ok);
        assert_eq!(held_tiles(), 0);
    }

    /// A window over the kept-tile cap keeps no copy of its queues.
    #[test]
    fn a_render_that_keeps_no_tiles_notes_no_queues() {
        let mut carry = Carry::new(take_held(), &request(), Accuracy::Fast);
        carry.start::<f32>(None);
        let q = carry.queue_chunks(area(&TILES), &[CHUNK], |_, _| queued(1));
        assert_eq!(q, [queued(1)]);
        assert!(carry.leaving.is_none());
    }

    /// High corrects a wider area than Fast, so a corrected tile can differ.
    /// The raw tiles still hold; a queue that read the tile does not.
    #[test]
    fn a_queue_is_dropped_when_a_tile_it_read_changed() {
        let mut changed = TILES;
        changed[20] = 6;
        fast(&request(), &TILES, 31);
        assert_eq!(high(&request(), &changed), (true, false));
        fast(&request(), &TILES, 19);
        assert_eq!(high(&request(), &changed), (true, true), "it never read it");
        // Tile 32 was outside Fast's area, so Fast's queue saw nothing there.
        fast(&request(), &TILES, 32);
        assert_eq!(high(&request(), &TILES), (true, false));
    }
}
