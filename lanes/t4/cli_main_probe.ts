// Lane t4: runs the ORIGINAL command line program (cli/src/main.ts of the reference build) with
// the arguments given after this script, behind the guard (scratch HOME, no variable naming the
// real home). Used under strace to see every file the original opens and under the netjail to
// see every connection it attempts.
// Run: env -i HOME=$PWD/lanes/t4/scratch/<name>/home PATH=$PATH TERM=dumb \
//   ./x js --preload ./lanes/t3/sea_stub.ts lanes/t4/cli_main_probe.ts <cli args...>
import { PK } from "./guard.ts";

const main = `${PK}/cli/src/main.ts`;
const args = process.argv.slice(2);
process.argv = [process.argv[0]!, main, ...args];
await import(main);
