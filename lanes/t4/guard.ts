// Lane t4: the guard every probe of this lane imports first. It moves the working directory under
// lanes/t4/scratch (so that nothing a probe or the original writes lands in the repository root)
// and refuses to run unless one of two homes holds:
// - a scratch home: HOME and os.homedir() are a directory under lanes/t4/scratch, and no other
//   environment value (PATH excepted) names the real home directory (read from /etc/passwd for
//   this uid: bun's os.userInfo() answers from HOME);
// - no home at all (T4_NO_HOME=1, run inside `unshare -U --map-user=<uid without a passwd entry>`
//   with HOME unset): os.homedir() must throw, and no environment value (PATH excepted) names the
//   home directory of any passwd entry, so that nothing the original reads can reach a real home.
// Use: import { scratchHome, scratch, noHome } from "./guard.ts";
import { mkdirSync, readFileSync } from "node:fs";
import { homedir } from "node:os";

export const scratch = `${import.meta.dir}/scratch`;
const refuse = (why: string): never => {
  console.log(`REFUSED: ${why}`);
  process.exit(2);
};
// `./x js` starts bun in the repository root: a working directory outside the scratch tree is
// replaced by lanes/t4/scratch/cwd before anything of the original is imported.
if (!`${process.cwd()}/`.startsWith(`${scratch}/`)) {
  mkdirSync(`${scratch}/cwd`, { recursive: true });
  process.chdir(`${scratch}/cwd`);
}
if (!`${process.cwd()}/`.startsWith(`${scratch}/`)) {
  refuse(`the working directory must be under ${scratch} (it is ${process.cwd()})`);
}
const passwd = readFileSync("/etc/passwd", "utf8")
  .split("\n")
  .map((line) => line.split(":"))
  .filter((fields) => fields.length >= 6);
const variablesNaming = (homes: string[]) =>
  Object.entries(process.env)
    .filter(([key, value]) => key !== "PATH" && key !== "_" && value !== undefined)
    .filter(([, value]) => homes.some((h) => (value as string).includes(h)))
    .map(([key]) => key);

let homedirText: string;
try {
  homedirText = homedir();
} catch (error) {
  homedirText = `<throws ${String(error)}>`;
}
export const noHome = process.env.T4_NO_HOME === "1";
if (noHome) {
  const homes = passwd
    .map((fields) => fields[5] ?? "")
    .filter((h) => h.length > 1 && h !== "/nonexistent");
  const leaks = variablesNaming(homes);
  if (process.env.HOME !== undefined || !homedirText.startsWith("<throws") || leaks.length > 0) {
    refuse(
      `no-home mode needs HOME unset and os.homedir() throwing (HOME set: ${process.env.HOME !== undefined}, homedir: ${homedirText.startsWith("<throws") ? "throws" : "answers"}, variables naming a passwd home: ${leaks.join(",") || "none"})`,
    );
  }
} else {
  const home = process.env.HOME ?? "";
  const uid = String(process.getuid?.() ?? -1);
  const realHome = passwd.find((fields) => fields[2] === uid)?.[5] ?? "";
  if (realHome.length < 2) refuse("the real home directory could not be read from /etc/passwd");
  const leaks = variablesNaming([realHome]);
  if (!home.startsWith(`${scratch}/`) || homedirText !== home || leaks.length > 0) {
    refuse(
      `HOME must be a directory under ${scratch} (HOME ok: ${home.startsWith(`${scratch}/`)}, homedir ok: ${homedirText === home}, variables naming the real home: ${leaks.join(",") || "none"})`,
    );
  }
}
export const scratchHome = noHome ? "" : (process.env.HOME as string);
export const REF = "/path/to/polybius-dev/ref/ZCodium-build";
export const PK = `${REF}/apps/zcode-cli/packages`;
