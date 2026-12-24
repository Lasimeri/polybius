// Lane t18 run 33: the colour library `shiki` of a probe, scripted, with an answer that waits for a
// gate. Import it after home_guard.ts; load what holds the original's components with `await import`
// afterwards (two plain imports whose modules await run side by side).
// The pieces and colours are those of components2_probe.ts, and of `ScriptedLibrary` in the tests of
// crates/zc-tui/src/app_shiki_highlighter.rs: a line is parted after each blank; the second piece has
// no colour, the third no font style, the others the styles 0, 1, 0, 2, 12, 15 in turn.
import { TUI } from "./react_probe.ts";
type Any = any;
const shiki: Any = await import(`${TUI}/node_modules/shiki/dist/index.mjs`);
let asked = 0;
let open: () => void = () => {};
let gate: Promise<void> = Promise.resolve();
const tokens = (line: string) => line.split(/(?<= )/).filter(Boolean).map((content, i) => ({ content, ...(i === 1 ? {} : { color: "#112233" }), ...(i === 2 ? {} : { fontStyle: [0, 1, 0, 2, 12, 15][i % 6] }) }));
const createHighlighter = async () => ({
  loadLanguage: () => gate,
  codeToTokens: (code: string) => {
    asked += 1;
    return { tokens: code.split("\n").map(tokens) };
  },
});
Bun.plugin({ name: "shiki", setup(build: Any) { build.module("shiki", () => ({ loader: "object", exports: { bundledLanguages: shiki.bundledLanguages, createHighlighter } })); } });
const { resetShikiHighlighterForTest } = await import(`${TUI}/src/app-shiki-highlighter.ts`);

/** The library knows nothing, and its next answers wait (the original waits 2.5 seconds for one). */
export const closeGate = () => {
  resetShikiHighlighterForTest();
  asked = 0;
  gate = new Promise((done) => { open = done; });
};
export const openGate = () => open();
/** How many patches the library was asked for since the gate was closed. */
export const patchesAsked = () => asked;
