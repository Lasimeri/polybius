// The bundled ripgrep WASM under bun, on a fixture that tests the ignore boundary: a .gitignore
// inside a search root that has no .git of its own while a parent directory has one. Prints the
// WASM answer; compare with native `rg ... -j1 --no-ignore-parent` run in the same root.
// Run: ./x js lanes/t2/rg_probe.ts
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
const root = "/path/to/polybius-dev/Rust-Port/lanes/t2/scratch/rg-boundary";
for (const [name, content] of [
  [".git/HEAD", "ref: refs/heads/main\n"],
  [".gitignore", "top.txt\n"],
  ["top.txt", "foo top\n"],
  ["sub/.gitignore", "hidden.txt\n"],
  ["sub/hidden.txt", "foo hidden\n"],
  ["sub/seen.txt", "foo seen\n"],
] as const) {
  mkdirSync(join(root, name, ".."), { recursive: true });
  writeFileSync(join(root, name), content);
}
const { ripgrep } = await import("/path/to/polybius-dev/ref/ZCodium-build/node_modules/ripgrep/lib/index.mjs");
const args = ["--no-config", "--hidden", "--color", "never", "--no-heading", "--with-filename", "--max-columns", "500", "--glob", "!.git", "--glob", "!**/.git/**", "-c", "-e", "foo", "--", "."];
for (const preopen of [root, join(root, "sub")]) {
  const result = await ripgrep(args, { buffer: true, env: {}, nodeWasi: false, preopens: { ".": preopen }, returnOnExit: true });
  console.log(preopen.slice(root.length) || "/", JSON.stringify(result));
}
