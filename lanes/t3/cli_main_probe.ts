// Lane t3: runs the ORIGINAL command line program (cli/src/main.ts of the reference build) with
// the arguments given after this script, refusing to start unless HOME and os.homedir() are a
// directory under lanes/t3/scratch and no other variable (PATH excepted) names the real home.
// Run: env -i HOME=$PWD/lanes/t3/scratch/<name>/home PATH=$PATH TERM=dumb \
//   ./x js --preload ./lanes/t3/sea_stub.ts lanes/t3/cli_main_probe.ts <cli args...>
import { readFileSync } from "node:fs";
import { homedir } from "node:os";

const scratch = `${process.cwd()}/lanes/t3/scratch`;
const home = process.env.HOME ?? "";
const uid = String(process.getuid?.() ?? -1);
const realHome =
  readFileSync("/etc/passwd", "utf8")
    .split("\n")
    .map((line) => line.split(":"))
    .find((fields) => fields[2] === uid)?.[5] ?? "";
const leaks = Object.entries(process.env)
  .filter(([key, value]) => key !== "PATH" && key !== "_" && value !== undefined)
  .filter(([, value]) => realHome.length > 1 && (value as string).includes(realHome))
  .map(([key]) => key);
if (realHome.length < 2 || !home.startsWith(`${scratch}/`) || homedir() !== home || leaks.length > 0) {
  console.log(`REFUSED: HOME must be a directory under ${scratch}; variables naming the real home: ${leaks.join(",") || "none"}`);
  process.exit(2);
}
const main = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/cli/src/main.ts";
process.argv = [process.argv[0]!, main, ...process.argv.slice(2)];
await import(main);
