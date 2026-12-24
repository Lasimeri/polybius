// Lane t18 run 27, item 1a: app-startup.tsx of the original, drawn by its own test renderer.
//   startup   one case (locale, directory, width, height) and every row of the screen, the empty
//             ones too, cut at the right end only
// Writes lanes/t18/startup_frame_probe.out ("label<TAB>json" lines, non-ASCII as \u escapes), read
// by the tests of crates/zc-tui/src/app_startup.rs.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/startup_frame_probe.ts [OUT]
import "./home_guard.ts";
import { writeFileSync } from "node:fs";
import { React, TUI } from "./react_probe.ts";
type Any = any;
const { act } = React as Any;
const { testRender } = await import(`${TUI}/../../../../node_modules/@mbears/opentui-react/test-utils.js`);
const { TuiStartupScreen } = await import(`${TUI}/src/app-startup.tsx`);
(globalThis as Any).IS_REACT_ACT_ENVIRONMENT = true;
const lines: string[] = [];
const ascii = (text: string) => text.replace(/[^\x20-\x7e]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);

const long = "/work/a directory with words/and-one-very-long-name-that-has-no-place-to-break-in-it/and more words/end";
const sizes = [[110, 32], [100, 60], [80, 24], [60, 13], [43, 12], [41, 11], [30, 14], [20, 20], [80, 10], [80, 8], [80, 5], [12, 6], [80, 1]];
const cases: Any[] = [
  ...sizes.map(([width, height]) => ({ locale: "en-US", workspaceDirectory: "/work", width, height })),
  ...["en-US", "zh-CN"].flatMap((locale) => [undefined, long].map((workspaceDirectory) => ({ locale, workspaceDirectory, width: 80, height: 24 }))),
  ...[60, 40, 25, 10].map((width) => ({ locale: "en-US", workspaceDirectory: long, width, height: 24 })),
  { locale: "en-US", workspaceDirectory: long, width: 25, height: 12 },
  { locale: "zh-CN", workspaceDirectory: "/work", width: 11, height: 24 },
];
for (const one of cases) {
  let view: Any;
  await act(async () => {
    view = await testRender(React.createElement(TuiStartupScreen, { options: { locale: one.locale, workspaceDirectory: one.workspaceDirectory }, onExit() {} }), { width: one.width, height: one.height });
    await view.renderOnce();
  });
  await act(async () => { await view.renderOnce(); });
  const rows = view.captureCharFrame().split("\n").map((row: string) => row.trimEnd()).slice(0, one.height);
  lines.push(`startup\t${ascii(JSON.stringify({ ...one, rows }))}`);
  await act(async () => { view.renderer.destroy(); });
}
writeFileSync(process.argv[2] ?? `${process.cwd()}/lanes/t18/startup_frame_probe.out`, `${lines.join("\n")}\n`);
console.log(`startup_frame_probe: ${lines.length} lines, machine paths ${lines.filter((line) => line.includes("/media/") || line.includes("/home/")).length}`);
process.exit(0);
