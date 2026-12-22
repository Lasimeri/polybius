// Lane t18 run 15, item 4: every value of the original's theme package (tui/src/theme/*.ts).
// Writes lanes/t18/theme_probe.out ("label<TAB>json" lines), read by the tests of
// crates/zc-tui/src/theme/*.rs.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/theme_probe.ts
import { writeFileSync } from "node:fs";
const T = await import("/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/tui/src/theme/index.ts");
const lines: string[] = [];
const out = (label: string, value: unknown) => lines.push(`${label}\t${JSON.stringify(value)}`);
out("dark", [T.DARK_TUI_THEME, T.themeToLegacyPalette(T.DARK_TUI_THEME)]);
out("light", [T.LIGHT_TUI_THEME, T.themeToLegacyPalette(T.LIGHT_TUI_THEME)]);
out("palette", Object.keys(T.palette).map((key) => T.palette[key]));
const resolved: unknown[] = [];
for (const preference of ["dark", "light", "auto", undefined])
  for (const terminal of ["dark", "light", null]) resolved.push(T.resolveTuiThemeMode(preference, terminal));
out("resolve", resolved);
const cases = [
  { themeMode: "light" },
  { themeMode: "blue", waited: "dark" },
  { waited: "throws", colors: { palette: ["#ffffff"], defaultBackground: "#101010" } },
  { waited: null, colors: { palette: ["#ffffff"] } },
  { waited: null, colors: { palette: [null], defaultBackground: null } },
  { waited: null, colors: { palette: [] } },
  { waited: null, colors: { palette: [], defaultBackground: "#fff" } },
  { waited: null, colors: { palette: [], defaultBackground: "#808080" } },
  { waited: null, colors: { palette: [], defaultBackground: "#818181" } },
  { waited: null, colors: { palette: ["#ffffff"], defaultBackground: "" } },
  { waited: "purple" },
];
for (const script of cases as any[]) {
  const asked: string[] = [];
  const mode = await T.resolveInitialTerminalThemeMode({
    themeMode: script.themeMode ?? null,
    waitForThemeMode: async (timeout: number) => {
      asked.push(`wait ${timeout}`);
      if (script.waited === "throws") throw new Error("no");
      return script.waited ?? null;
    },
    getPalette: async ({ size, timeout }: { size: number; timeout: number }) => {
      asked.push(`palette ${size} ${timeout}`);
      if (!script.colors) throw new Error("no");
      return script.colors;
    },
  });
  out("terminal", { ...script, mode, asked });
}
writeFileSync(`${process.cwd()}/lanes/t18/theme_probe.out`, `${lines.join("\n")}\n`);
console.log(lines.length);
