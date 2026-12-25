#!/usr/bin/env bash
# The Rust half of `pnpm run verify`, and the same phases CI's `rust` job runs.
#
# Runs LAST in `verify`, after `vp test`, per issue #219 - on the reasoning that
# a cold cargo build should not sit in front of the phases that fail fastest.
# That premise was re-measured on 2026-09-05 and the numbers below replace an
# earlier header claiming "1.62s cold, 0.84s warm" - wrong by more than a
# hundredfold, and impossible for a script that runs the crate's tests twice.
# Warm, each phase timed on its own: `cargo test --locked -p fmw-noise
# --features poison` 82.4s, `cargo test --locked --workspace` 26.0s, the
# wasm32 release build 2.8s, `cargo deny check` 0.6s, fmt + clippy 0.3s.
# That is 112.0s, which is 54% of `pnpm run verify` and its LARGEST phase.
# The `cargo doc` phase added in #388 does not move that total: 0.03s warm and
# 0.7s cold, because `--no-deps` rustdoc on a zero-dependency crate compiles
# nothing at all.
#
# The poison phase runs only the tests in POISONED_TESTS (since 2026-11-26).
# Perturbing every op drives the code into much slower paths, so a test costs
# several times more poisoned than clean. Running the whole crate poisoned
# spent most of the phase on tests whose poisoned results nothing read; the
# note after the list has the measurement. An older note here said narrowing
# bought nothing: it measured a `fixtures::` filter, which kept the expensive
# unlisted tests.
#
# The cost that IS real is the FIRST run on a machine with no Rust: rustup
# installs the pinned toolchain and its components before anything here runs.
# `pnpm run verify` now needs a cargo, which it did not before.
set -euo pipefail
cd "$(dirname "$0")/.."

echo "==> cargo fmt --check"
cargo fmt --all --check

echo "==> cargo clippy"
cargo clippy --locked --all-targets --all-features -- -D warnings

echo "==> cargo doc (broken intra-doc links)"
# `rustdoc::broken_intra_doc_links` is a RUSTDOC lint - not a rustc lint and not
# a clippy one - so `cargo clippy -D warnings` above can never fire on it, and
# nothing else here runs rustdoc at all. That blind spot shipped two broken
# links through a fully green gate in #387: deleting a documented item left the
# module doc above it linking to a function that no longer existed. See #388.
#
# `--document-private-items` is load-bearing rather than thorough. Without it
# rustdoc only checks links on PUBLIC items, and 2 of the 11 broken links this
# phase was added to clear were invisible to that view - both in
# `cliffs/catalog.rs`, on private items. The public view is the weaker net, and
# this crate is `publish = false` with mostly private internals anyway.
#
# That is a planted result, not a reading of the flag's docs: re-breaking the
# link on `cliffs/catalog.rs:379` - a doc on a PRIVATE item - leaves the public
# view exiting 0, having missed it, while this command exits 101.
#
# Scoped to the one lint rather than `-D warnings`. Four `private_intra_doc_links`
# and four `redundant_explicit_links` warnings stand deliberately: the first are
# public docs in `voronoi_noise.rs` pointing at private items, which resolve
# under the flag above, and a blanket deny would also let a future rustdoc
# release redden untouched code by adding a lint.
#
# Cheap enough not to need a caveat, and measured on THIS command rather than a
# shorter one: 0.67/0.67/0.70s over three cold runs in a fresh target dir, and
# 0.03s warm. `fmw-noise` has zero dependencies, so `--no-deps` rustdoc
# compiles nothing - this is 0.6% of a 112s job.
RUSTDOCFLAGS="-D rustdoc::broken_intra_doc_links" \
  cargo doc --locked --no-deps --workspace --document-private-items

echo "==> cargo test"
cargo test --locked --workspace

echo "==> anti-vacuity: the gate must FAIL against a deliberately broken port"
# A parity test that passes against a broken port is worth nothing, so the gate
# proves it can fail rather than asserting it can (#220). `--features poison`
# perturbs every op's returned value; each op's tier-1 fixture test must go red.
# The list of those tests comes first, because the poisoned run executes ONLY
# them (see the note after the list).
#
# It must be red for the RIGHT reason, per op.
#
# "the suite went red" is too weak a check, which is measured rather than
# assumed: until #220's second batch, `basis_noise` carried the only poison
# hook, and because every ported op composed it, one hook reddened everything.
# The five primitives added in that batch compose it in NONE of their paths, so
# a suite-level check would have passed while five ports had no anti-vacuity
# control at all.
#
# Adding an op therefore means adding its tier-1 test here. A list rather than a
# pattern, for the same reason `SUPPORTED_VERSIONS` is a list rather than a
# range: a pattern silently accepts something nobody checked.
#
# Entries are FULL test paths, not bare names. That changed with #224, and the
# reason is worth keeping: Fulgora's land argmax needed a control that the ocean
# test's control could not stand in for, and the only test that can see it is a
# unit test living beside the op in `tiles::fulgora_catalog`. Requiring every
# entry to sit in `fixtures::` would have meant either moving that test away
# from its op or leaving the argmax with no control of its own.
POISONED_TESTS=(
  fixtures::reproduces_all_512_points_of_the_basis_noise_fixture_exactly
  # The near-zero gradient slots (#455), through the same point kernel.
  fixtures::reproduces_every_value_of_the_axis_fixture_exactly
  # The chunk-grid kernel (#451) carries the same `poison` hook on its result.
  fixtures::reproduces_every_value_of_the_chunk_grid_fixture_exactly
  fixtures::the_chunk_function_reproduces_the_fixture_through_the_games_own_call_shape
  fixtures::reproduces_every_value_of_the_multioctave_grid_fixture
  fixtures::reproduces_every_value_of_the_quick_vp_grid_fixture
  fixtures::reproduces_the_multioctave_fixture_exactly
  fixtures::reproduces_the_variable_persistence_fixture_exactly
  fixtures::reproduces_the_quick_multioctave_fixture_exactly
  fixtures::reproduces_the_quick_persistence_wrapper_exactly
  fixtures::reproduces_the_random_penalty_fixture_exactly
  fixtures::reproduces_the_games_distance_from_nearest_point_at_all_26_positions
  fixtures::computes_the_games_real_starting_lake_for_seed_123456
  fixtures::reproduces_every_starting_lake_distance_in_the_fixture
  fixtures::reproduces_the_recovered_candidate_draw_stream_bit_exactly
  fixtures::reproduces_every_game_captured_candidate_set
  fixtures::reproduces_every_game_captured_spot_selection_probe
  fixtures::reproduces_the_games_per_cell_voronoi_draw_across_all_nine_seed_series
  # f64_result hooks on the elevation, aux and moisture fields move the gap.
  fixtures::the_last_nauvis_pixel_is_a_known_argmax
  fixtures::the_last_vulcanus_pixel_is_a_known_argmax
  # The same two pixels on the point kernel, against the game's own scores (Task 7).
  fixtures::the_last_nauvis_pixel_on_the_point_kernel_against_the_game
  fixtures::the_last_vulcanus_pixel_on_the_point_kernel_against_the_game
  fixtures::reproduces_the_jitter_zero_voronoi_fixture_exactly
  fixtures::reproduces_the_jittered_voronoi_fixture_exactly
  fixtures::reproduces_the_voronoi_point_inversion_lattice_exactly
  fixtures::reproduces_the_voronoi_search_range_fixture_and_rejects_the_wrong_ring
  fixtures::reproduces_the_games_pow_operator_at_every_position
  fixtures::reproduces_the_native_multisample_shift_at_all_150_comparisons
  fixtures::the_multisample_port_implements_the_one_tile_channel_only
  fixtures::reproduces_every_game_captured_seed_variable
  fixtures::reproduces_the_games_slider_rescale_at_all_seven_probe_points
  fixtures::reproduces_the_fulgora_shared_layer_at_every_captured_position
  # The same layer with the islands frequency slider moved (#535).
  fixtures::reproduces_the_fulgora_shared_layer_at_every_island_frequency
  fixtures::reproduces_the_fulgora_cell_classification_at_every_captured_position
  fixtures::reproduces_the_fulgora_elevation_chain_at_every_captured_position
  # The same chain with both islands sliders moved (#535).
  fixtures::reproduces_the_fulgora_elevation_chain_with_both_island_sliders_moved
  fixtures::reproduces_the_games_starting_spot_at_angle_at_every_case
  fixtures::typing_the_dunes_constant_f32_reaches_exactly_zero_residual
  fixtures::puts_fulgora_land_and_ocean_where_the_game_puts_them
  fixtures::reproduces_the_fulgora_ruins_layer_at_every_captured_position
  fixtures::the_ruins_walls_constant_is_the_same_f32_case_as_dunes
  fixtures::reproduces_the_fulgora_scrap_probability_at_every_captured_position
  fixtures::puts_every_fulgora_tile_where_the_game_puts_it

  # Phase 5 (#225), Vulcanus. Its hook is `poison::f64_result` on the plasma
  # output; the two multioctave fields inherit `basis_noise`'s own hook.
  fixtures::reproduces_the_vulcanus_helper_layer_at_every_captured_position
  fixtures::reproduces_the_vulcanus_crack_layer_at_every_captured_position
  fixtures::reproduces_the_vulcanus_climate_layer_at_every_captured_position
  fixtures::reproduces_the_vulcanus_spawn_layer_at_every_captured_position
  fixtures::reproduces_the_vulcanus_biome_layer_at_every_captured_position
  fixtures::reproduces_the_vulcanus_elevation_surface_at_every_captured_position
  fixtures::reproduces_the_vulcanus_temperature_at_every_captured_position
  fixtures::reproduces_the_vulcanus_resource_layer_at_every_captured_position
  # The spot cone's own hook, which moved to `spot_field::spot_cone_max`.
  expressions::vulcanus_resources::tests::the_shared_spot_query_is_the_vulcanus_one_bit_for_bit
  # Aquilo's starting cones, spot fields and well probabilities. The size-0
  # case reds through the starting cones' hook and the basement passing
  # through `spot_cone_max`'s.
  fixtures::aquilo_resource_fields_match_the_game_default
  fixtures::aquilo_resource_fields_match_the_game_size0
  fixtures::aquilo_resource_fields_match_the_game_moved
  # Aquilo's terrain fields. Every field reads basis_noise or Voronoi hooks;
  # the elevation also carries `poison::f64_result`.
  fixtures::aquilo_terrain_fields_match_the_game_default
  fixtures::aquilo_terrain_fields_match_the_game_size0
  fixtures::aquilo_terrain_fields_match_the_game_moved
  fixtures::aquilo_elevation_and_aux_match_the_game_at_default_levers
  # Aquilo's nine tile scores (through `poison::f64_result`) and winner
  # (through `poison::index_result` in `argmax`).
  fixtures::aquilo_tile_scores_match_the_game
  fixtures::aquilo_tile_winner_matches_the_game
  # The two iceberg probabilities, through `poison::f64_result` in
  # `iceberg_probabilities`. The first also reds through the field's hooks; the
  # second feeds the game's own peaks, so only the formula's hook reaches it.
  fixtures::aquilo_iceberg_probabilities_match_the_game
  fixtures::the_aquilo_iceberg_formula_reproduces_the_game_from_its_own_peaks
  # The game's amplitude-corrected form (#254), through basis_noise's hook.
  fixtures::the_games_amplitude_corrected_form_reproduces_the_wrapper_fixture_exactly
  # Aquilo's entity stream (#492): the per-chunk generator's roll, through
  # `poison::bool_result` in `placement::generate`. A flipped roll queues a
  # different set of entities and moves every later draw in the chunk.
  fixtures::aquilo_real_surface_replay_places_every_entity_the_game_did
  fixtures::the_tiny_vent_lands_where_the_game_puts_it
  # The shipped real-surface path (#553): corrected tiles, then apply, graded
  # against the 1024 capture. Poisoned it places 0 of 69 and 0 of 43.
  fixtures::aquilo_real_surface::aquilo_entities_replay_the_real_surface
  # Gleba (#454). The climate fields carry `poison::f64_result` on the
  # elevation, moisture, aux and temperature, and `terrace` carries its own on
  # both terrace results (its unit test reds under poison). The tile scores
  # carry it in `probabilities`, and the winner reds through
  # `poison::index_result` in `argmax` as well as every field under it.
  fixtures::gleba_climate_fields_match_the_game
  fixtures::gleba_tile_scores_match_the_game
  fixtures::gleba_tile_winner_matches_the_game
  # The real-surface grade (slice 2): the same argmax hook over 65,536 tiles,
  # through the chunk-grid kernel rather than the point kernel.
  fixtures::gleba_raw_tiles_against_the_real_surface
  # The same tiles after tile correction (`tiles::correction`), which reads
  # nothing but the argmax, so the argmax hook is what reaches it.
  fixtures::gleba_corrected_tiles_against_the_real_surface
  # Nauvis against a real surface: the raw argmax through `poison::index_result`
  # in `NauvisTileCatalog::resolve`, and the corrected tiles that read it.
  fixtures::nauvis_real_surface::nauvis_raw_tiles_against_the_real_surface
  fixtures::nauvis_real_surface::nauvis_corrected_tiles_against_the_real_surface
  fixtures::nauvis_real_surface::nauvis_corrected_tiles_against_the_real_coast
  # Fulgora against its real surface: the twelve-way argmax's own
  # `poison::index_result` reaches the raw grade and, through it, the corrected
  # one (64,969 and 65,150 of 65,536 wrong under poison, measured).
  fixtures::fulgora_real_surface::fulgora_raw_tiles_against_the_real_surface
  fixtures::fulgora_real_surface::fulgora_corrected_tiles_against_the_real_surface
  # Fulgora's scrap, ruins, rocks and cliffs (#400): the fields read the
  # poisoned noise primitives, and the replay reaches the generator's roll.
  # Watched going red under `--features poison`: every field short of its
  # 468, and the replay with 2,223 fulgurites too many.
  fixtures::fulgora_entities::fulgora_entity_fields_match_the_game
  fixtures::fulgora_entities::fulgora_entities_match_the_real_surface
  # Gleba's stone and stromatolites (#454, slice 3): the resource fields carry
  # `poison::f64_result` on the iron probability and the stone richness, and
  # the real-surface replay reaches the generator's `poison::bool_result` roll.
  fixtures::gleba_entities::gleba_resource_fields_match_the_game
  fixtures::gleba_entities::gleba_entities_replay_the_real_surface
  # Gleba's plants (#454, slice 4): the plant fields carry `poison::f64_result`
  # on the water-cane probability and read the poisoned moisture and aux, and
  # the replay reaches the generator's `poison::bool_result` roll.
  fixtures::gleba_plants::gleba_plant_fields_match_the_game
  fixtures::gleba_plants::gleba_plants_replay_the_real_surface
  # Gleba's cliffs (#454): `cliffiness_basic` carries `poison::f64_result`,
  # and the replay reaches the cliff crossing hook and the generator's roll.
  fixtures::gleba_cliffs::gleba_cliff_fields_match_the_game
  fixtures::gleba_cliffs::gleba_cliffs_replay_the_real_surface
  # Gleba's pentapod nests (#454, slice 6): the enemy-base field reads the
  # basis noise and spot hooks, the penalty carries `random_penalty`'s own
  # `poison::f64_result`, and the replay reaches the generator's roll.
  # Watched going red under `--features poison`: the live enemy-base bucket
  # 0 of 1,130, the replay 0 of 9 nests.
  fixtures::gleba_nests::gleba_nest_fields_match_the_game
  fixtures::gleba_nests::gleba_nests_replay_the_real_surface
  # Nauvis's rocks and trees (#16): the fields read the poisoned climate and
  # basis noise, and the real-surface replay reaches the generator's
  # `poison::bool_result` roll. Watched going red under `--features poison`.
  fixtures::nauvis_entities::nauvis_tree_and_rock_fields_match_the_game
  fixtures::nauvis_entities::nauvis_trees_replay_the_real_surface
  # Nauvis's cliffs (#16, slice 4): `cliff_elevation_nauvis` reads the
  # poisoned hills and the gate carries `poison::bool_result`, and the replay
  # reaches the cliff crossing hook and the generator's roll. Watched going
  # red under `--features poison`: the fields 474 and 0 of 1,536.
  fixtures::nauvis_cliffs::nauvis_cliff_fields_match_the_game
  fixtures::nauvis_cliffs::nauvis_cliffs_replay_the_real_surface

  # The tile argmax is a DISCRETE output, so `poison::f64_result` cannot reach
  # it - a one-ULP nudge essentially never changes which side of a comparison a
  # value falls on. Its control is `poison::index_result` in
  # `tiles::vulcanus_catalog::resolve_tile`, the same hook Fulgora's argmax uses.
  fixtures::puts_every_vulcanus_tile_where_the_game_puts_it
  fixtures::classifies_every_vulcanus_lava_tile_correctly
  fixtures::puts_every_vulcanus_tile_where_the_game_puts_it_at_a_real_saves_surface_seed
  tiles::vulcanus_catalog::tests::an_exact_tie_resolves_to_the_earlier_tile_in_order
  # Vulcanus against a real surface: the same hook over 65,536 tiles, raw and
  # after tile correction, which reads nothing but the argmax. Both red under
  # poison (the corrected grade reads 64,368 by name; 2026-11-26), about 49 s
  # for the pair, which share one raw grid.
  tiles::vulcanus_correction::tests::vulcanus_raw_tiles_against_the_real_surface
  tiles::vulcanus_correction::tests::vulcanus_corrected_tiles_against_the_real_surface

  tiles::fulgora_catalog::tests::an_exact_tie_resolves_to_the_earlier_tile_in_land_order

  # Phase 6 (#226), the Nauvis tile argmax. Same shape as Vulcanus's: the
  # 21-way winner is a DISCRETE output, so `poison::f64_result` cannot reach it
  # and its control is `poison::index_result` in
  # `tiles::nauvis_catalog::NauvisTileCatalog::resolve`.
  #
  # Both tests here are red ONLY because of that hook, and that was measured
  # rather than assumed. Deleting the `index_result` call and re-running under
  # poison leaves BOTH GREEN - so numeric poison applied to every field beneath
  # the catalog moves not one of the 153 tiles.
  #
  # That is a stronger result than Vulcanus's comment above, which this block
  # first copied: there the end-to-end test is red whether or not the argmax has
  # a control, because its ocean/biome hooks move classifications. Here nothing
  # but `index_result` can redden either test, which is the tile argmax's
  # absorbing property stated as a measurement.
  fixtures::puts_every_nauvis_tile_where_the_game_puts_it_at_all_three_seeds
  tiles::nauvis_catalog::tests::an_exact_tie_resolves_to_the_earlier_tile_in_order

  # Phase 6 (#226), the Nauvis resource layer. NO hook of its own, for the same
  # reason no phase-6 expression layer has one: everything under it composes
  # `basis_noise`, `fast_cbrt`, `random_penalty`, `distance_from_nearest_point`
  # and `spot_selection`, all of which already carry theirs. Adding a seventh
  # would give these two tests no control they do not already have.
  #
  # They are listed anyway, and that is the point of a NAMED list rather than a
  # suite-level "did anything fail": these are the only tests that grade
  # `resources::regular_patches` and `resources::starting_patches` against the
  # game, and a future change that made them unreachable from every hook would
  # be a port with no measurement behind it.
  fixtures::reproduces_the_games_regular_resource_patches_at_every_captured_position
  fixtures::reproduces_the_games_combined_resource_patches_at_every_captured_position
  # The two cube roots of #261: `folded_cbrt` has its own hook, and this is the
  # test that grades it against the game.
  fixtures::the_folded_and_the_running_cube_root_each_reproduce_the_games_own

  # Phase 6 (#226), the Nauvis tree layer. No hook of its own either: every
  # species composes `basis_noise` through `multioctave_noise`, and the climate
  # boxes read `moisture` and `temperature`, all of which already carry theirs.
  #
  # The third test here is the one worth naming. It scores both fixtures WITHOUT
  # the capture-grid snap, so it is the control on the snap rather than on the
  # port - and it is still listed, because a perturbation has to move it too. A
  # test that stayed green under poison while its snapped twin went red would
  # mean the two were not measuring the same thing.
  fixtures::reproduces_the_games_tree_layer_at_every_captured_position
  fixtures::reproduces_the_games_tree_layer_at_moved_control_levers
  fixtures::the_capture_grid_snap_is_worth_a_third_of_the_tree_agreement

  # Phase 6 (#226), the Nauvis cliff and rock fields. One hook between them,
  # `poison::bool_result` on `cliffs::fields::NauvisCliffFields::cliffiness`,
  # and it was added because a measurement demanded it rather than because the
  # discrete-output rule predicted it.
  #
  # Built with no hook on that line, the gate test stayed GREEN at 0 mismatches
  # while `..._cliff_elevation_at_both_seeds` - which shares the same
  # `NauvisShared` and therefore the same perturbed chain - fell from 355 exact
  # to 227. So numeric poison really does move everything underneath the gate,
  # and not one of its 2,048 answers changes with it: the closest any position
  # sits to the cutoff is 2.344133e-4, against about 6e-8 for one f32 ULP there.
  # With the hook live the same test reports 1024 of 1024 mismatches.
  #
  # The two continuous fields need no hook of their own - `cliff_elevation` and
  # `rock_density` both compose `basis_noise`, which carries its own.
  fixtures::reproduces_the_games_nauvis_cliff_elevation_at_both_seeds
  fixtures::reproduces_the_games_nauvis_cliffiness_gate_exactly_at_both_seeds
  fixtures::reproduces_the_games_nauvis_rock_density_at_every_captured_position

  # Phase 6 (#226), the Nauvis enemy-base layer. No hook of its own: the field
  # composes `basis_noise`, `distance_from_nearest_point` and `spot_selection`,
  # all of which carry theirs, and the last of those already covers the discrete
  # half - which spots survive the trim.
  #
  # Both listed tests were watched going red rather than assumed to. The second
  # is worth naming because its control is THIN: it counts positions where the
  # clamped probability is positive, and `probability` is 0 at 990 of 1032
  # positions, so a perturbation has to push one across zero to be seen. It
  # does - 42 becomes 43 at seed 123456 - but that is one position, so do not
  # read it as a strong gate. The field test above it is the real one.
  fixtures::reproduces_the_games_enemy_base_field_at_both_seeds
  fixtures::reproduces_the_games_full_enemy_base_probability_at_the_derived_spacing
  fixtures::the_enemy_fixture_is_mostly_basement_so_the_probability_would_grade_nothing

  # The field at the game's starting_area_radius, six starting areas. Same
  # hooks as the field test above, watched going red under `--features poison`.
  fixtures::the_enemy_field_follows_the_games_starting_area_radius

  # Phase 5's second half (#225), the cliff stack. Three hooks, because three
  # ops here can be wrong independently and one red test would otherwise stand
  # in for all of them:
  #
  #   - `poison::f64_result` on `cliffiness_basic`, the only numeric field;
  #   - `poison::crossing_result` on `crosses_cliff`, whose output is a
  #     TRI-STATE classification a numeric hook cannot reach;
  #   - `poison::sweep_order` on `fixImpossibleCells`, which has no value to
  #     bend at all - only a choice of which edge to clear;
  #   - `poison::bool_result` on `isCliffConnected` and the ore rejection.
  #
  # The two `cliffs::placement` tests are here rather than only the fixtures:
  # under poison the crossing hook moves every edge in the lattice, so the
  # end-to-end test is red whether or not the sweep has a control.
  fixtures::places_every_vulcanus_cliff_where_the_game_places_it
  fixtures::reproduces_the_vulcanus_cliff_fields_at_every_captured_corner
  cliffs::placement::tests::a_crossing_needs_a_band_a_sign_and_the_cliffiness_gate
  cliffs::placement::tests::the_sweep_clears_the_first_clearable_edge_in_l_t_r_b_order
  cliffs::connections::tests::connection_is_a_parity_test_and_not_a_do_they_touch_test

  # Phase 5, part 3 (#225) - the rock and resource overlays.
  #
  # The rock probability FIELD inherits `basis_noise`'s hook, the way the two
  # Vulcanus multioctave fields do: `vulcanus_decorative_knockout` is a bare
  # two-octave call and both rock expressions compose it.
  fixtures::reproduces_the_vulcanus_rock_fields_at_every_captured_position

  # The placement ROLL's accept is a CLASSIFICATION, so its hook is
  # `poison::bool_result` rather than a numeric one - a one-ULP nudge to a
  # probability changes which side of `U < probability` a draw falls on
  # essentially never. It is hooked inside `resolve_chunk` rather than on
  # `placed()`'s return so the perturbation also cascades through the
  # order-dependent collision pass, which is what the second test here sees.
  #
  # Neither test reads a game fixture, and that is deliberate rather than a
  # gap: the game's own entity counts are per 512x512 region, and scoring one
  # region costs ~33s in a debug build - the same order as the cliff connection
  # test that already took this script to 1m50s. The roll is graded against
  # those counts on the TypeScript side (`test/entityDensity.spec.ts`), and the
  # two ports are byte-identical through `test/wasmVulcanusRenderParity.spec.ts`.
  placement::roll::tests::with_no_gates_the_set_is_the_bare_roll
  placement::roll::tests::collision_keeps_the_first_tile_in_the_games_processing_order

  # The geyser's probability is its own small expression over a field the
  # resource layer already grades, so it gets `poison::f64_result` and the one
  # test that pins its value.
  resources::vulcanus_catalog::tests::the_measured_peak_is_far_below_a_solid_ores

  # Fulgora scrap's placement roll (#363). No hook of its own: it composes
  # `resolve_chunk`'s `poison::bool_result`, the same one the two
  # `placement::roll` entries above read, and its probability comes from
  # `expressions::fulgora_scrap`, which `fixtures::reproduces_the_fulgora_scrap_
  # probability_at_every_captured_position` already grades.
  #
  # Watched going red rather than assumed to: the perturbation inverts every
  # accept, so the window's placements go from 177 to 16,207 of 16,384 and the
  # test's upper bound trips.
  #
  # Its sibling `the_collision_box_cannot_reject_anything` is deliberately
  # ABSENT. That one compares a poisoned arm against a poisoned arm, so the
  # perturbation cancels and it stays green - the relational shape `poison.rs`
  # records for the capture-grid snap test. Adding it here would fail the gate
  # for being correct.
  resources::fulgora_catalog::tests::places_a_strict_nonempty_subset_of_the_footprint
  # The ocean gate (#201) asks `tiles::fulgora_ocean::ocean_tile`, whose
  # `poison::bool_result` flips every answer, so both gate tests go red.
  resources::fulgora_catalog::tests::chunk_zero_four_places_no_scrap_on_the_ocean
  resources::fulgora_catalog::tests::the_ocean_gate_brings_scrap_density_to_the_games_counts

  # A game-graded test of `cliffs::connections`, which is on no render path.
  # It runs the cascade over the game's own destruction set, so it is the
  # cheapest of the apply-stage tests (11 s clean, 42 s poisoned on hammond).
  #
  # Until 2026-11-26 this slot held
  # `the_apply_stage_beats_the_crossing_stage_on_three_counts_and_loses_on_none`
  # (deleted later on 2026-11-26, because it graded the apply stage the app
  # never runs). Under poison it cost 97 s, the slowest test in this list, so it
  # set the wall time of the whole poisoned run. The swap lost no control, which
  # was measured before that deletion: with the connections hook
  # (`poison::bool_result` in `is_cliff_connected`) switched off, both
  # apply-stage tests still failed, because the crossing and sweep hooks redden
  # them first. Only this one is listed now. The hook's own control is the unit test
  # `connection_is_a_parity_test_and_not_a_do_they_touch_test` listed above,
  # which goes green with the hook off and red with it on.
  fixtures::the_games_own_destruction_set_reproduces_the_game_exactly

  # Phase 6 (#226), Nauvis. The shared sub-tree's own hook is
  # `poison::f64_result` on `cliff_ringbreak` - the layer's own arithmetic on
  # top of the warp, rather than one of the octave fields, which inherit
  # `basis_noise`'s hook already.
  #
  # `the_nauvis_offset_seeds_are_the_crc32_of_their_expression_names` is
  # deliberately NOT here. It compares two `u32` constants against numbers
  # worked out by hashing a string, so there is no ULP to bend and a wrong
  # constant fails it with or without the feature - the same class as
  # `the_random_penalty_seed_word_matches_the_measured_formula`. See
  # `crates/fmw-noise/src/poison.rs`.
  fixtures::reproduces_the_nauvis_cliff_offset_chain_at_every_captured_position
  # The same chain on 2.1.23, at the corners where the cliffiness gate flips.
  fixtures::reproduces_the_nauvis_cliff_offset_chain_and_gate_at_the_flip_corners

  # `elevation_lakes` / `elevation_island`. Same reasoning again: every value in
  # that tree composes `basis_noise`, so the layer adds no hook of its own.
  fixtures::reproduces_the_games_elevation_lakes_tree_at_every_captured_position
  fixtures::reproduces_the_games_elevation_island_tree_at_every_captured_position
  fixtures::reproduces_the_games_lakes_and_island_trees_where_the_persistence_forms_differ

  # `elevation_nauvis`, and the `added_cliff_elevation = 0` variant that
  # `cliff_elevation_nauvis` depends on. `the_cliff_elevation_term_moves_...`
  # is NOT here: it compares the GAME's own two columns against each other and
  # our two trees against each other, so a perturbation applies to both sides
  # and cancels - the relational shape `poison.rs` records for the capture-grid
  # snap test.
  fixtures::reproduces_the_games_elevation_nauvis_tree_at_every_captured_position
  fixtures::reproduces_the_games_elevation_nauvis_no_cliff_variant_at_both_seeds

  # The three climate expressions. `temperature_basic` composes nothing but
  # `quick_multioctave_noise`, so it is the shallowest thing in the Nauvis port
  # - and the only one that reaches the game bit-exactly.
  fixtures::reproduces_the_games_aux_at_every_captured_position
  fixtures::reproduces_the_games_moisture_at_every_captured_position
  fixtures::reproduces_the_games_temperature_bit_for_bit_at_every_captured_position

  # The Vulcanus solid-ore roll (#84). Its hook is `poison::index_result` on the
  # tile index, because a one-ULP nudge to `rp` almost never moves a
  # thresholded tile. The fixture test would go red through `basis_noise`
  # alone, so the unit test beside the op is the control that only the index
  # hook can redden: it compares the roll against the raw batch, and the value
  # hook bends both sides alike.
  fixtures::the_vulcanus_ore_roll_is_the_chunk_batch
  resources::vulcanus_ore_roll::tests::every_tile_of_a_chunk_reads_its_own_draw_of_the_chunk_batch

  # The operators at their edges (#532): the hooks in `modulo`,
  # `folded_three_halves`, `enemy_density` and the reciprocal branch of
  # `noise_machine_pow`, which nothing above reaches on its own.
  fixtures::noise_op_edges::reproduces_the_games_pow_modulo_and_clamp_at_their_edges
  fixtures::noise_op_edges::reproduces_the_games_cliff_cutoff_at_every_richness
  fixtures::noise_op_edges::reproduces_the_games_enemy_spot_density_with_both_sliders_moved
  # Ore patches whose spacing ties, and the cliff generator's corners (#535).
  fixtures::noise_op_edges::the_ore_patches_agree_with_the_game_where_the_spacing_ties
  fixtures::cliff_lattice::the_cliff_generator_reads_the_grid
)

# The poisoned run executes ONLY the listed tests (`--exact` with every name as
# a filter). Nothing reads the poisoned result of any other test: the check
# below asks about these names and nothing else. Running the whole crate
# poisoned, as this script did until 2026-11-26, spent most of the phase on
# tests whose results were thrown away. Measured on 2026-11-26 at ccb2cfb
# (hammond, 16 threads): 590 of the 818 poisoned CPU-seconds went to the 440
# unlisted tests, including the four most expensive tests in the crate.
#
# An earlier measurement here said narrowing bought nothing. That filter was
# `fixtures::`, which kept the expensive unlisted cliff and apply-stage tests,
# so it was a different cut from this one.
#
# `set -e` is why the run is written with a trailing `|| true`: a non-zero exit
# is the PASS here, and an unguarded call would abort the script on success.
POISON_OUT=$(cargo test --locked -p fmw-noise --features poison -- --exact \
  "${POISONED_TESTS[@]}" 2>&1 || true)

if ! grep -q "^test result: FAILED" <<<"$POISON_OUT"; then
  echo "ERROR: the port's tests PASSED with --features poison." >&2
  echo "       The gate cannot see a one-ULP error, so it is not a gate." >&2
  echo "       See crates/fmw-noise/src/poison.rs - an earlier version of this" >&2
  echo "       control perturbed a gradient-table slot instead, and the" >&2
  echo "       fixtures could not resolve it." >&2
  exit 1
fi

# With a filter, a listed name that no longer exists (renamed, deleted) simply
# does not run. Say so, rather than reporting it as a test that stayed green.
for t in "${POISONED_TESTS[@]}"; do
  if grep -q "^test ${t} \.\.\. FAILED" <<<"$POISON_OUT"; then
    continue
  fi
  if grep -q "^test ${t} \.\.\. " <<<"$POISON_OUT"; then
    echo "ERROR: ${t} stayed GREEN under --features poison." >&2
    echo "       Its op has no live poison hook, so nothing proves that test" >&2
    echo "       can fail. Add one - see crates/fmw-noise/src/poison.rs." >&2
  else
    echo "ERROR: ${t} did not run under --features poison." >&2
    echo "       No test has that exact path any more. If it was renamed or" >&2
    echo "       moved, update POISONED_TESTS above." >&2
  fi
  exit 1
done

# The filter must not shrink the run below the list: every listed test ran.
RAN=$(grep -cE "^test [^ ]+ \.\.\. (ok|FAILED|ignored)" <<<"$POISON_OUT" || true)
if [ "$RAN" -ne "${#POISONED_TESTS[@]}" ]; then
  echo "ERROR: the poisoned run executed ${RAN} tests; POISONED_TESTS lists ${#POISONED_TESTS[@]}." >&2
  echo "       A duplicate entry, or a name that matches no test, causes this." >&2
  exit 1
fi

echo "==> zero dependencies in anything that ships"
# `--edges normal` excludes dev- and build-dependencies, so this is a statement
# about the artifact rather than about the toolchain. See spec section 4.2.
EXTERNAL=$(cargo tree --locked --workspace --edges normal --prefix none \
  | awk 'NF {print $1}' | sort -u | grep -vxE 'fmw-noise|fmw-wasm' || true)
if [ -n "$EXTERNAL" ]; then
  echo "ERROR: shipped crates gained dependencies:" >&2
  echo "$EXTERNAL" >&2
  exit 1
fi

echo "==> committed engine.wasm matches its source"
# Byte identity rather than a rebuild-and-retest fallback, because #218
# measured it holding: the same source and profile built on macOS/aarch64 and
# on an ubuntu x86_64 runner produce the same 599 bytes and the same sha256.
#
# That property was conditional on something #218 could not have known, because
# the module had no generic std code in it yet: whether `rust-src` is installed.
# `wasm-rustflags.sh` carries the measurement and the fix, and is sourced by
# `build-wasm.sh` too - the producer and the checker must pass identical flags
# or this comparison fails against a module that is perfectly current (#299).
# shellcheck source=scripts/wasm-rustflags.sh
. "$(dirname "$0")/wasm-rustflags.sh"

cargo build --locked --release --target wasm32-unknown-unknown -p fmw-wasm
if ! cmp -s target/wasm32-unknown-unknown/release/fmw_wasm.wasm \
             src/noise/wasm/engine.wasm; then
  echo "ERROR: src/noise/wasm/engine.wasm is stale." >&2
  echo "Rebuild it with ./scripts/build-wasm.sh and commit the result." >&2
  exit 1
fi

echo "==> cargo deny"
# Probe by ASKING CARGO, not with `command -v cargo-deny`. Measured: after
# `cargo install cargo-deny`, the binary lands in $CARGO_HOME/bin, which is not
# necessarily on PATH - cargo finds its own subcommands there regardless. So
# `command -v` reported it missing and this step skipped itself while
# `cargo deny check` ran fine by hand, which is the worst shape a guard can
# take: green, and not checking anything.
if cargo deny --version >/dev/null 2>&1; then
  cargo deny check
else
  echo "SKIP: cargo-deny not installed locally."
  echo "      Install with: cargo install cargo-deny --locked --version 0.20.2"
  echo "      CI always runs it, so this cannot be skipped on the way to main."
fi
