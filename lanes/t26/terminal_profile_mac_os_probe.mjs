// Rows of packages/services/src/terminal/terminalProfileMacOs.ts, over values in memory alone. Every
// path, font and plist in it is INVENTED. No program is started and no file of a user is read:
// node:child_process, node:fs and node:os of the original are doubles, whole, and every call to them
// is recorded. node:path is node's own.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/terminal_profile_mac_os_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/terminal_profile_mac_os_probe.mjs record
//
// Taken under node 26.15.0; 24.14.0, which the original pins, is not measured.
import { writeFileSync } from "node:fs";
import { registerHooks } from "node:module";

const ORIGINAL =
  "file:///path/to/polybius-dev/ref/ZCodium-build/packages/services/src/terminal/terminalProfileMacOs.ts";
const OUT = new URL("./terminal_profile_mac_os_probe.out", import.meta.url);

// The doubles. A specifier that the original imports is resolved to a module that holds nothing but a
// way to `globalThis.doubles`; the real one is not reached.
const NAMES = {
  "node:child_process": "execFileSync",
  "node:fs": "existsSync",
  "node:os": "homedir",
};
const doubled = [];
registerHooks({
  resolve(specifier, context, next) {
    const name = NAMES[specifier];
    if (context.parentURL !== ORIGINAL || name === undefined) return next(specifier, context);
    doubled.push(specifier);
    const source = `export const ${name} = (...given) => globalThis.doubles.${name}(...given);`;
    return { url: `data:text/javascript,${encodeURIComponent(source)}`, shortCircuit: true };
  },
});

let calls = [];
let script = { present: true, text: "{}" };
globalThis.doubles = {
  execFileSync(program, args, options) {
    calls.push({ call: "run", program, args, options });
    if (script.fails !== undefined) throw new Error(script.fails);
    return script.text;
  },
  existsSync(path) {
    calls.push({ call: "exists", path });
    return script.present;
  },
  homedir() {
    calls.push({ call: "homedir" });
    return "/fixture/system";
  },
};

const original = await import(ORIGINAL);
if (doubled.toSorted().join() !== Object.keys(NAMES).toSorted().join()) {
  throw new Error("the doubles do not hold");
}
const [iterm, terminal] = original.createMacOsTerminalProfileDetectors();

const realPlatform = Object.getOwnPropertyDescriptor(process, "platform");
/** Runs one detector and answers what it answered, or the name of the error it threw. */
function run(detector, platform, env, given) {
  calls = [];
  script = given;
  Object.defineProperty(process, "platform", { ...realPlatform, value: platform });
  try {
    return { value: detector.detect(env) };
  } catch (error) {
    return { throws: error.name };
  } finally {
    Object.defineProperty(process, "platform", realPlatform);
  }
}

const rows = [];
const HOME = { HOME: "/fixture/user" };

/** A whole case: the environment, what stands there, what the program does, every call. */
function detect(name, detector, given, env = HOME, platform = "darwin") {
  const { plist, ...rest } = given;
  const whole = { present: true, ...(plist === undefined ? {} : { text: JSON.stringify(plist) }), ...rest };
  const end = run(detector, platform, env, whole);
  rows.push({ kind: "detect", name, detector: detector.id, platform, env, given: whole, ...end, calls });
}

const answer = (detector, plist) => run(detector, "darwin", HOME, { present: true, text: JSON.stringify(plist) });
const bookmarks = (...list) => ({ "New Bookmarks": list });
const settings = (value) => ({ "Default Window Settings": "S", S: value });

/** The font of an iTerm2 profile. */
const named = (font) => rows.push({ kind: "named", font, ...answer(iterm, bookmarks({ "Normal Font": font })) });
/** A colour of an iTerm2 profile. */
const color = (given) => rows.push({ kind: "color", color: given, ...answer(iterm, bookmarks({ "Foreground Color": given })) });
/** The size of a Terminal profile, beside a font that has a size of its own. */
const size = (given) => rows.push({ kind: "size", size: given, ...answer(terminal, settings({ FontSize: given, Font: "F 20" })) });
/** An archived font: the bytes of `text`, one for each unit. */
const archived = (text) => {
  const data = Buffer.from(text, "latin1").toString("base64");
  rows.push({ kind: "archived", text, data, ...answer(terminal, settings({ Font: { NS: data } })) });
};
/** What node's own base64 makes of a text. */
const decode = (text) => rows.push({ kind: "decode", text, hex: Buffer.from(text, "base64").toString("hex") });

/** Every chain of one to three pieces. */
function chains(pieces) {
  const found = [];
  let last = [""];
  for (let length = 1; length <= 3; length += 1) {
    last = last.flatMap((head) => pieces.map((piece) => head + piece));
    found.push(...last);
  }
  return found;
}

const FONT = { "Normal Font": "Fixture-Mono 13" };
const found = bookmarks(FONT);

function small() {
  detect("linux", iterm, { plist: found }, HOME, "linux");
  detect("no-file", iterm, { plist: found, present: false });
  detect("plain", iterm, { plist: found });
  named("Fixture-Mono 13");
  color("#abc");
  size(12);
  archived("\u0000aMenlo-Regular\u0000");
  decode("TWVubG8");
}

function record() {
  // The platform, the home and the path.
  for (const detector of [iterm, terminal]) {
    const plist = detector === iterm ? found : settings({ FontName: "Fixture" });
    for (const platform of ["darwin", "linux", "win32", "freebsd"]) detect("platform", detector, { plist }, HOME, platform);
    detect("no-file", detector, { plist, present: false });
    detect("program-fails", detector, { fails: "the double's" });
  }
  const homes = {
    trimmed: { HOME: " /fixture/user\n" },
    "trimmed-no-break-space": { HOME: "\u00a0/fixture/user\ufeff" },
    "next-line-stays": { HOME: "/fixture/user\u0085" },
    "empty-home": { HOME: "", USERPROFILE: "/fixture/profile" },
    "blank-home": { HOME: " \t", USERPROFILE: " /fixture/profile " },
    "home-before-profile": { HOME: "/fixture/user", USERPROFILE: "/fixture/profile" },
    none: {},
    "both-blank": { HOME: " ", USERPROFILE: "" },
    "begins-with-a-dash": { HOME: "-o" },
    "begins-with-two-dashes": { HOME: "--/x" },
    "a-dash-behind-a-dot": { HOME: "./-o" },
    "a-dash-behind-a-step-up": { HOME: "a/../-o" },
    relative: { HOME: "fixture/user" },
    dot: { HOME: "." },
    root: { HOME: "/" },
    "not-plain": { HOME: "/fixture//a/../user/" },
  };
  for (const [name, env] of Object.entries(homes)) detect(name, iterm, { plist: found }, env);

  // The program's text.
  const texts = {
    "text-empty": "",
    "text-no-json": "{",
    "text-array": "[]",
    "text-null": "null",
    "text-number": "1",
    "text-string": '"a"',
    "text-byte-order-mark": "\ufeff{}",
    "text-trailing-blank": '{"New Bookmarks":[{"Normal Font":"F 13"}]}\n',
    "text-member-twice": '{"New Bookmarks":[],"New Bookmarks":[{"Normal Font":"F 13"}]}',
    "text-infinite-color":
      '{"New Bookmarks":[{"Normal Font":"F","Foreground Color":{"red":1e999,"green":1,"blue":1}}]}',
    "text-infinite-alpha": '{"New Bookmarks":[{"Foreground Color":{"red":1,"green":1,"blue":1,"alpha":1e999}}]}',
    "text-minus-zero": '{"New Bookmarks":[{"Foreground Color":{"red":-0,"green":-0.0,"blue":1,"alpha":-0}}]}',
    "text-minus-zero-font": '{"New Bookmarks":[{"Normal Font":-0}]}',
    "text-long-float": '{"New Bookmarks":[{"Normal Font":0.1000000000000000055511151231257827}]}',
    "text-big-number": '{"New Bookmarks":[{"Normal Font":12345678901234567890}]}',
  };
  for (const [name, text] of Object.entries(texts)) detect(name, iterm, { text });

  // Which iTerm2 profile is taken.
  const other = { "Normal Font": "Other 14" };
  const chosen = { ...FONT, "Default Bookmark": true };
  const lists = {
    "no-list": { "New Bookmarks": FONT },
    "list-empty": bookmarks(),
    "default-second": bookmarks(other, chosen),
    "default-twice": bookmarks(other, chosen, { "Normal Font": "Third 15", "Default Bookmark": true }),
    "default-is-a-text": bookmarks(other, { ...FONT, "Default Bookmark": "Yes" }),
    "default-is-one": bookmarks(other, { ...FONT, "Default Bookmark": 1 }),
    "default-says-nothing": bookmarks({}, other, { "Default Bookmark": true }, FONT),
    "no-objects": bookmarks(null, "a", 1, [FONT], other),
    "nothing-in-any": bookmarks({}, { "Normal Font": " " }, { "Foreground Color": "red" }),
    "throws-before-a-good-one": bookmarks({ "Normal Font": { toString: 1 } }, other),
    "throws-behind-a-good-one": bookmarks(other, { "Normal Font": { toString: 1 } }),
  };
  for (const [name, plist] of Object.entries(lists)) detect(name, iterm, { plist });

  // The colours by their names.
  const hex = (index) => `#0000${index.toString(16).padStart(2, "0")}`;
  const upper = {};
  const lower = {};
  for (let index = 0; index < 17; index += 1) {
    upper[`ANSI ${index} Color`] = hex(index);
    lower[`Ansi ${index} Color`] = hex(index + 32);
  }
  const itermColors = Object.fromEntries(
    ["Foreground", "Background", "Cursor", "Cursor Text", "Selection", "Bold"].map((name, index) => [`${name} Color`, hex(index + 64)]),
  );
  detect("colors-all", iterm, { plist: bookmarks({ ...itermColors, ...lower }) });
  detect("colors-upper", iterm, { plist: bookmarks(upper) });
  detect("colors-both", iterm, { plist: bookmarks({ ...upper, ...lower }) });
  detect("colors-first-spelling-null", iterm, { plist: bookmarks({ ...upper, "Ansi 3 Color": null, "Ansi 4 Color": "red" }) });
  const plain = ["Black", "Red", "Green", "Yellow", "Blue", "Magenta", "Cyan", "White"];
  const terminalColors = Object.fromEntries(
    [
      "TextColor", "BackgroundColor", "CursorColor", "SelectionColor", "CursorTextColor",
      ...plain.map((name) => `ANSI${name}Color`),
      ...plain.map((name) => `ANSIBright${name}Color`),
    ].map((name, index) => [name, hex(index)]),
  );
  detect("terminal-colors-all", terminal, { plist: settings(terminalColors) });

  // Which Terminal settings are taken.
  const a = { FontName: "A" };
  const b = { FontName: "B" };
  const taken = {
    "startup-alone": { "Startup Window Settings": "A", A: a },
    "default-alone": { "Default Window Settings": "B", B: b },
    "startup-first": { "Startup Window Settings": "A", "Default Window Settings": "B", A: a, B: b },
    "startup-missing": { "Startup Window Settings": "A", "Default Window Settings": "B", B: b },
    "startup-says-nothing": { "Startup Window Settings": "A", "Default Window Settings": "B", A: {}, B: b },
    "startup-is-a-list": { "Startup Window Settings": "A", "Default Window Settings": "B", A: [a], B: b },
    "startup-is-null": { "Startup Window Settings": "A", "Default Window Settings": "B", A: null, B: b },
    "startup-throws": { "Startup Window Settings": "A", "Default Window Settings": "B", A: { Font: { toString: 1 } }, B: b },
    "name-trimmed": { "Default Window Settings": " B ", B: b, " B ": a },
    "name-blank": { "Default Window Settings": " ", " ": a },
    "name-is-a-number": { "Default Window Settings": 1, 1: a },
    "name-of-the-prototype": { "Startup Window Settings": "__proto__", "Default Window Settings": "B", B: b },
    "name-constructor": { "Startup Window Settings": "constructor", "Default Window Settings": "B", B: b },
    "no-names": { A: a },
  };
  for (const [name, plist] of Object.entries(taken)) detect(name, terminal, { plist });

  // Which font and size of a Terminal profile are taken.
  const menlo = Buffer.from("\u0000aMenlo\u0000", "latin1").toString("base64");
  const fonts = {
    "font-name-as-it-is": { FontName: " A-B 12 ", Font: "C 13" },
    "font-name-blank": { FontName: " ", Font: "C-D 13" },
    "font-name-is-a-number": { FontName: 5, Font: "C-D 13" },
    "font-blank": { Font: " " },
    "font-only-dashes": { Font: "-- 13" },
    "font-a-dash": { Font: "-" },
    "font-archived": { Font: { NS: menlo } },
    "font-archived-with-size": { Font: { NS: menlo }, FontSize: 13 },
    "font-archived-blank": { Font: { NS: " " } },
    "font-archived-null": { Font: { NS: null } },
    "font-archived-a-number": { Font: { NS: 12345678 } },
    "font-archived-a-list": { Font: { NS: [menlo] } },
    "font-archived-an-object": { Font: { NS: {} } },
    "font-archived-throws": { Font: { NS: { toString: 1 } } },
    "font-no-archive": { Font: {} },
    "font-is-a-list": { Font: [menlo] },
    "font-is-a-list-with-a-size": { Font: ["C 13"] },
    "font-is-a-number": { Font: 13 },
    "font-is-true": { Font: true },
    "font-throws": { Font: { toString: 1 } },
    "font-throws-behind-a-name": { FontName: "A", Font: { toString: 1 } },
    "font-throws-behind-a-size": { FontName: "A", FontSize: 13, Font: { toString: 1 } },
    "size-alone": { FontSize: 13 },
  };
  for (const [name, value] of Object.entries(fonts)) detect(name, terminal, { plist: settings(value) });

  // Font names.
  for (const text of [
    "", " ", "12", " 12", "Monaco", "Monaco 12", "Monaco 12 ", "Monaco-Regular 12.5", "Fira  Code-Retina  14",
    "F 5", "F 5.99", "F 6", "F 72", "F 72.0", "F 72.01", "F 73", "F 007", "F 12.", "F .5", "F 1.2.3", "F 1 2", "F -12",
    "F +12", "F 1e1", "F\n12", "F\t12\n", "F\u00a012", "F\ufeff12", "F\u008512", "F\u200b12", "F \u0661\u0662",
    "\u00a0F-G\u3000", "\u0085F 12", "- 12", "A--B", "\u00c9-\u4e2d 12",
  ]) named(text);
  for (const text of chains([" ", "12", ".5", "-", "A"])) named(text);
  for (const value of [
    null, true, false, 0, 12, 12.5, 1e21, 1e-7, [], ["M-N 12"], ["A", "B 13"], [null, 1], [[1, 2], 3], [true], [{}],
    [1.5, "x 14"], {}, { a: 1 }, { NS: "A 12" }, { toString: 1 }, { toString: null }, { toString: "a" }, { toString: {} },
    [{ toString: 1 }], [[{ toString: 1 }]], { join: 1 }, { valueOf: 1 }, { a: { toString: 1 } },
  ]) named(value);

  // Sizes.
  for (const value of [
    null, true, 5.999, 6, 13, 13.5, 72, 72.001, -13, "13", " 13 ", "13pt", "0x10", "Infinity", "1e1", ".7e1", "", "abc", "13,5",
    "\u008513", "\u00a013", [13], { a: 1 },
  ]) size(value);

  // Colours.
  for (const text of [
    "#abc", "#ABCDEF", "#abcd", "#abcde", "#abcdef12", "#abcdef1", "#ab", "#ggg", " #abc\n", "#abc #abc", "abc",
    "rgb(1,2,3)", "RGBA(1", " rgba(", "rgb (1,2,3)", "rgbb(1)", "xrgb(1)", "red", "", "\u0085#abc",
  ]) color(text);
  const rgb = (red, green, blue, more = {}) => ({ "Red Component": red, "Green Component": green, "Blue Component": blue, ...more });
  for (const value of [
    null, 1, true, [], {}, rgb(0, 0.5, 1), rgb(1.0001, 2, 255), rgb(255.5, 256, 65535), rgb(65535.5, 0, 0), rgb(-0.1, 0, 0),
    rgb("0.5", " 1 ", "128px"), rgb("", 0, 0), rgb("1e2", "-1e2", 0), rgb("1e2", ".5", "0x9"), rgb("-0", "Infinity", 0),
    rgb(true, 0, 0), rgb([1], 0, 0), rgb(0, 0), rgb(0, null, 0), rgb(0.001, 0.002, 0.00196078431372549),
    rgb(0.0137254901960784, 0.4980392156862745, 0.99803921568), rgb(0.1, 0.3, 0.7),
    { red: 1, green: 0, blue: 0 }, { Red: 1, Green: 0, Blue: 0 }, { red: 1, Green: 0, "Blue Component": 0 },
    { "Red Component": null, red: 1, green: 0, blue: 0 }, { "Red Component": "x", red: 1, green: 0, blue: 0 },
    { red: 0, Red: 1, green: 0, blue: 0 },
    ...[
      0, 0.12345, 0.0005, 0.0004, 0.5, 0.9994, 0.9995, 0.9996, 1, 1.5, 128, 254.99, 255, 300, 65535, 70000, -1, null, "0.25", "x", true,
    ].map((alpha) => rgb(1, 0, 0, { "Alpha Component": alpha })),
    rgb(1, 0, 0, { alpha: 0.5 }), rgb(1, 0, 0, { Alpha: 0.5 }), rgb(1, 0, 0, { Opacity: 0.5 }),
    rgb(1, 0, 0, { "Alpha Component": null, alpha: 0.5 }), rgb(1, 0, 0, { Opacity: 0.2, alpha: 0.5 }),
  ]) color(value);

  // Archived fonts. A run is a stretch of the letters that the search takes.
  const words = ["Mono", "Code", "Nerd", "Powerline", "Console", "Menlo", "Monaco", "Courier", "Cascadia", "Consolas", "Hack", "Meslo"];
  for (const word of words) for (const text of [word, `${word}-Regular`, `a${word}`, `x ${word.toUpperCase()} 1`, `Z${word.toLowerCase()}`]) archived(text);
  for (const text of [
    "", "Arial", "Menlo Mono", "MenloMenlo", "Menlo-Regular;Fira Code", "Fira Code;SF Mono", "Arial;SF Mono", "Mono;Code;aHack",
    "1Menlo", "1aMenlo", "-.a Menlo", "MMono", "MonoMono", "aMon\u00f3o", "\u00e9Menlo", "\u00e9aMenlo\u00e9b", "a\nMenlo", "a/Menlo;bHack",
    "SF Mono 12", "SF-Mono_x.y-12.5", "a--Menlo--", "bplist00\u0010\u0001NSFontName_SFMono-Regular\u0000X$classes", "ConsoleConsolas",
    "\u017fMono", "aMeslo".repeat(3), " aHack ", "aHack 12 ", "aHack 12\u0000",
  ]) archived(text);
  for (const text of chains(["Mono", "hack", "x", "-", "1", ";"])) archived(text);

  // node's base64.
  for (const text of [
    "", "T", "TW", "TWU", "TWVu", "TWVub", "TWVubG8", "TWVubG8=", "TWVubG8==", "TWVubA", "TWVubA=", "TWVubA==", "TWVubA===",
    "TW Vu\nbG8=", "TW!Vu*bG8", "TWVu=bG8", "TWVu==bG8", "TW==VubG8", "T=WVu", "=TWVu", "====", "-_-_", "+/+/", "-/_+", "TWVu.bG8",
    "TWV\u0141bG8", "TWVu\u4e2dbG8", "\u0154WVu", "TWVu\u0000bG8", "TWVubG9", "TWVubB", "[object Object]", "12345678", "\u00d4WVu",
    "TWVu\ud834\udd1ebG8",
  ]) decode(text);
}

const mode = process.argv[2];
if (mode !== "small" && mode !== "record") throw new Error("small or record");
rows.push({
  kind: "meta",
  engine: `node ${process.versions.node}`,
  doubled: doubled.toSorted(),
  detectors: [iterm, terminal].map(({ id, platforms }) => ({ id, platforms })),
  note: "no program was started and no file was read; paths, fonts and plists are invented",
});
mode === "small" ? small() : record();

const line = (row) =>
  JSON.stringify(row).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const text = rows.map((row) => `${line(row)}\n`).join("");
if (/1TB|\/home/.test(text)) throw new Error("a row names this machine");
if (mode === "small") {
  for (const row of rows.slice(1)) console.log(line({ ...row, given: undefined }));
} else {
  writeFileSync(OUT, text, { flag: "wx" });
  const counts = {};
  for (const { kind } of rows) counts[kind] = (counts[kind] ?? 0) + 1;
  console.log(JSON.stringify({ rows: rows.length, ...counts, throws: rows.filter((row) => row.throws).length }));
}
