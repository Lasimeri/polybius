// Lane t4: the guard every probe of this lane imports first. It refuses to run unless HOME and
// os.homedir() are a directory under lanes/t4/scratch, and unless no other environment value
// (PATH excepted) names the real home directory (read from /etc/passwd for this uid: bun's
// os.userInfo() answers from HOME), so that nothing the original reads or writes can reach the
// user's real files.
// Use: import { scratchHome, scratch } from "./guard.ts";
import { readFileSync } from "node:fs";
import { homedir } from "node:os";

export const scratch = `${process.cwd()}/lanes/t4/scratch`;
const home = process.env.HOME ?? "";
const uid = String(process.getuid?.() ?? -1);
const realHome =
  readFileSync("/etc/passwd", "utf8")
    .split("\n")
    .map((line) => line.split(":"))
    .find((fields) => fields[2] === uid)?.[5] ?? "";
if (realHome.length < 2) {
  console.log("REFUSED: the real home directory could not be read from /etc/passwd");
  process.exit(2);
}
const leaks = Object.entries(process.env)
  .filter(([key, value]) => key !== "PATH" && key !== "_" && value !== undefined)
  .filter(([, value]) => realHome.length > 1 && (value as string).includes(realHome))
  .map(([key]) => key);
if (!home.startsWith(`${scratch}/`) || homedir() !== home || leaks.length > 0) {
  console.log(
    `REFUSED: HOME must be a directory under ${scratch} (HOME ok: ${home.startsWith(`${scratch}/`)}, homedir ok: ${homedir() === home}, variables naming the real home: ${leaks.join(",") || "none"})`,
  );
  process.exit(2);
}
export const scratchHome = home;
export const REF = "/path/to/polybius-dev/ref/ZCodium-build";
export const PK = `${REF}/apps/zcode-cli/packages`;
