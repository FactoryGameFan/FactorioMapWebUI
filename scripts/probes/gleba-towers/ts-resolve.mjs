// Lets Node load the app's own TypeScript, whose relative imports name no
// extension (`from "./request"`), the way Vite resolves them. Node strips the
// types itself; this only adds `.ts` to a relative specifier that has no
// extension. Used by `capture.ts` beside it, which scores towers through the
// same code the app runs:
//
//   node --import ./scripts/probes/gleba-towers/ts-resolve.mjs scripts/probes/gleba-towers/capture.ts
import { registerHooks } from "node:module";

registerHooks({
  resolve(specifier, context, next) {
    const relative = specifier.startsWith("./") || specifier.startsWith("../");
    // Vite turns an image import into its URL; nothing a probe runs reads one.
    if (relative && specifier.endsWith(".png")) {
      return { url: 'data:text/javascript,export default ""', shortCircuit: true };
    }
    if (relative && !/\.(?:[cm]?[jt]s|json|wasm)$/.test(specifier)) {
      return next(`${specifier}.ts`, context);
    }
    return next(specifier, context);
  },
});
