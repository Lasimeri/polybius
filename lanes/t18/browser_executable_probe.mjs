// Lane t18: rows of the original's adapters/src/browser/executable.ts without its load, from its
// compiled form (dist) under node. The library's executablePath() is scripted. No browser, no network:
// the module only asks the file system. What this machine has installed is never recorded: outside the
// scratch directory every file is made absent, and the row holds the paths that were asked for.
// One JSON object per line, ASCII.
// Run: HOME=$PWD/lanes/t18/scratch/home /usr/bin/node lanes/t18/browser_executable_probe.mjs
import fs from "node:fs";
import { syncBuiltinESMExports } from "node:module";
import { resolve } from "node:path";

const here = import.meta.dirname;
if (!process.env.HOME || !`${resolve(process.env.HOME)}/`.startsWith(`${here}/scratch/`)) {
  console.error("browser_executable_probe: HOME must lie under lanes/t18/scratch/");
  process.exit(78);
}
if (process.versions.bun) {
  console.error("browser_executable_probe: this record is node's");
  process.exit(1);
}
const base = resolve(here, "../../..");
const scratch = `${base}/target/t18/probe-scratch/browser_executable`;

const lines = [];
const row = (kind, fields) =>
  lines.push(
    JSON.stringify({ kind, ...fields })
      .replaceAll(scratch, "SCRATCH")
      .replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`),
  );

// The files, in the order in which they are made. `mode` is octal text, `to` the target of a link.
const files = [
  { path: "bin", type: "file", mode: "755" },
  { path: "owner", type: "file", mode: "700" },
  { path: "plain", type: "file", mode: "644" },
  { path: "groupOnly", type: "file", mode: "610" },
  { path: "othersOnly", type: "file", mode: "601" },
  { path: "dir", type: "dir", mode: "755" },
  { path: "linkBin", type: "link", to: "bin" },
  { path: "linkPlain", type: "link", to: "plain" },
  { path: "linkDir", type: "link", to: "dir" },
  { path: "linkLost", type: "link", to: "missing" },
];
const under = (root, vendor, name) => ({ path: `${root}/${vendor}/Application/${name}`, type: "file", mode: "644" });
files.push(under("pf", "Google/Chrome", "chrome.exe"));
files.push(under("pf86", "Chromium", "chrome.exe"));
files.push(under("local", "Microsoft/Edge", "msedge.exe"));
files.push(under("local", "Google/Chrome", "chrome.exe"));

fs.mkdirSync(scratch, { recursive: true });
for (const file of files) {
  const path = `${scratch}/${file.path}`;
  if (file.type === "link") {
    if (!fs.lstatSync(path, { throwIfNoEntry: false })) fs.symlinkSync(file.to, path);
    continue;
  }
  if (file.type === "dir") {
    fs.mkdirSync(path, { recursive: true });
  } else {
    fs.mkdirSync(resolve(path, ".."), { recursive: true });
    fs.writeFileSync(path, "placeholder\n");
  }
  fs.chmodSync(path, Number.parseInt(file.mode, 8));
}
row("files", { files });

// From here on a file outside the scratch directory does not exist, and every question is noted.
const asked = [];
const realExists = fs.existsSync;
fs.existsSync = (path) => {
  asked.push(path);
  return String(path).startsWith(`${scratch}/`) && realExists(path);
};
syncBuiltinESMExports();
const { resolveInstalledBrowserExecutable, validateExplicitBrowserExecutable } = await import(
  `${base}/ref/ZCodium-build/apps/zcode-cli/packages/adapters/dist/browser/executable.js`
);

const outcome = (work) => {
  try {
    const value = work();
    return { value: value === undefined ? null : value };
  } catch (error) {
    return { error: { name: error.name, message: error.message } };
  }
};

// The explicit path: every file, and texts that are no path of a file, on three platforms.
const texts = [
  ...files.slice(0, 10).map((file) => `${scratch}/${file.path}`),
  `${scratch}/missing`,
  `${scratch}/bin/`,
  `${scratch}/./dir/../bin`,
  `${scratch}/b\u00e4r`,
  `${scratch}/bin\0x`,
  "",
  " ",
  "chrome",
  "./chrome",
  "~/chrome",
  " /chrome",
  "C:\\chrome.exe",
];
for (const platform of ["linux", "darwin", "win32"]) {
  row("explicit", { platform, path: null, ...outcome(() => validateExplicitBrowserExecutable(undefined, platform)) });
  for (const path of texts) {
    row("explicit", { platform, path, ...outcome(() => validateExplicitBrowserExecutable(path, platform)) });
  }
}

// The installed browser. `library` is what the scripted executablePath() does.
const env = {
  none: {},
  all: { PROGRAMFILES: `${scratch}/pf`, "PROGRAMFILES(X86)": `${scratch}/pf86`, LOCALAPPDATA: `${scratch}/local` },
  second: { PROGRAMFILES: `${scratch}/none`, "PROGRAMFILES(X86)": `${scratch}/pf86`, LOCALAPPDATA: `${scratch}/local` },
  third: { LOCALAPPDATA: `${scratch}/local` },
  blank: { PROGRAMFILES: "", "PROGRAMFILES(X86)": "  ", LOCALAPPDATA: `${scratch}/none` },
  odd: { PROGRAMFILES: `${scratch}/none//x/../y/`, "PROGRAMFILES(X86)": "rel", LOCALAPPDATA: " /pad " },
  lower: { ProgramFiles: `${scratch}/pf`, localappdata: `${scratch}/local` },
};
const libraries = [
  { returns: `${scratch}/bin` },
  { returns: `${scratch}/plain` },
  { returns: `${scratch}/missing` },
  { returns: "" },
  { throws: "the library has no browser for this system" },
];
const installed = (platform, envName, library, executablePath) => {
  let calls = 0;
  const playwright = {
    chromium: {
      executablePath() {
        calls += 1;
        if (library.throws) throw new Error(library.throws);
        return library.returns;
      },
    },
  };
  asked.length = 0;
  const result = outcome(() =>
    resolveInstalledBrowserExecutable(playwright, {
      platform,
      env: env[envName],
      ...(executablePath === undefined ? {} : { executablePath }),
    }),
  );
  row("installed", {
    platform,
    env: env[envName],
    library,
    executablePath: executablePath ?? null,
    calls,
    asked: [...asked],
    ...result,
  });
};
for (const library of libraries) {
  for (const platform of ["linux", "darwin", "freebsd"]) installed(platform, "none", library);
  for (const envName of Object.keys(env)) installed("win32", envName, library);
}
for (const path of [`${scratch}/owner`, `${scratch}/plain`, "", "chrome"]) {
  for (const platform of ["linux", "win32"]) installed(platform, "all", libraries[0], path);
}

fs.writeFileSync(`${here}/browser_executable_probe.out`, `${lines.join("\n")}\n`);
console.log(`browser_executable_probe: ${lines.length} lines`);
