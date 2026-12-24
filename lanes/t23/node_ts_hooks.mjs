// Lane t23 run 22: lets real node load the original's sources: a name that ends in .js and has no file
// means the .ts (or .tsx) file beside it. The TypeScript of the reference tree takes the types away
// (node's own way refuses parameter properties).
// Use: import "./node_ts_hooks.mjs" before the first dynamic import of an original.
import fs from "node:fs";
import { createRequire, registerHooks } from "node:module";
import { fileURLToPath } from "node:url";

const ts = createRequire("/path/to/polybius-dev/ref/ZCodium-build/package.json")("typescript");

registerHooks({
  resolve(specifier, context, next) {
    try {
      return next(specifier, context);
    } catch (error) {
      if (!error.url?.startsWith("file:")) throw error;
      const path = fileURLToPath(error.url);
      const other = [path.replace(/\.js$/, ".ts"), path.replace(/\.js$/, ".tsx"), `${path}.ts`, `${path}/index.ts`]
        .find((it) => it !== path && fs.existsSync(it));
      if (!other) throw error;
      return next(`file://${other}`, context);
    }
  },
  load(url, context, next) {
    if (!/^file:.*\.tsx?$/.test(url)) return next(url, context);
    const source = ts.transpileModule(fs.readFileSync(fileURLToPath(url), "utf8"), {
      compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2022, jsx: ts.JsxEmit.ReactJSX },
    }).outputText;
    return { format: "module", source, shortCircuit: true };
  },
});
