// Lane t18: a probe never runs with a real home directory. Every probe imports this file first,
// before any other import: modules run in the order of their imports, so nothing of the original
// and no line of the probe runs unless HOME lies under lanes/t18/scratch/.
import { resolve } from "node:path";
const scratch = `${import.meta.dir}/scratch/`;
if (!process.env.HOME || !`${resolve(process.env.HOME)}/`.startsWith(scratch)) {
  console.error("home_guard: HOME must lie under lanes/t18/scratch/; run HOME=$PWD/lanes/t18/scratch/home ./x js <probe>");
  process.exit(78);
}
