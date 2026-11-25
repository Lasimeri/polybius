// Prints what the original locale.ts answers for the edge cases pinned in
// crates/zc-i18n/src/locale.rs. Run: ./x js lanes/s03/pin_locale.ts
import {
  detectLocale,
  isSupportedLocale,
  isUiLocale,
  resolveLocale,
} from "/path/to/polybius-dev/ZCodium/apps/zcode-cli/packages/i18n/src/locale.ts";

const values = [
  " en_US.UTF-8@euro ",
  "ZH",
  "zh_Hans_CN",
  "Fa_ir",
  "fa-IR",
  "english",
  "enx",
  ".UTF-8",
  "@euro",
  "c",
  "C.UTF-8",
  "posix",
  " zh﻿",
  "",
];
for (const value of values) {
  console.log(JSON.stringify(value), "->", resolveLocale("auto", value), "| detect", detectLocale({ intlLocale: value }));
}
const envCases: Array<[string, Record<string, string | undefined>, string | null | undefined]> = [
  ["language list", { LANGUAGE: " : fr : ::fa_IR: en" }, undefined],
  ["blank language", { LANGUAGE: "  " }, undefined],
  ["empty LANG then intl", { LANG: "" }, "en"],
  ["LANG before LC_ALL?", { LANG: "fr", LC_ALL: "fa" }, undefined],
  ["undefined value", { LC_ALL: undefined, LANG: "zh" }, undefined],
];
for (const [name, env, intlLocale] of envCases) {
  console.log(name, "->", detectLocale({ env, intlLocale }));
}
console.log("no input ->", detectLocale());
console.log(isSupportedLocale("fa-IR"), isSupportedLocale("auto"), isSupportedLocale("en_US"), isSupportedLocale(undefined));
console.log(isUiLocale("auto"), isUiLocale("fr-FR"), isUiLocale(undefined));
