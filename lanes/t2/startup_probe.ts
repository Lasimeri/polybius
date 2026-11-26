// Length (UTF-16 units) and SHA-256 of the long texts of the Bash startup path: the embedded
// search preludes and the shell init snapshot creation scripts. Run: ./x js lanes/t2/startup_probe.ts
import { createHash } from "node:crypto";
const P = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/adapters/src/exec";
const prelude = await import(`${P}/embedded-search-prelude.ts`);
const snap = await import(`${P}/shell-init-snapshot.ts`);

const digest = (label: string, text: string | undefined) =>
  console.log(`${label}\t${text === undefined ? "undefined" : `${text.length} ${createHash("sha256").update(text).digest("hex")}`}`);

digest("argv0 posix", prelude.buildEmbeddedSearchPreludeContent({ kind: "embedded-search", backend: { kind: "argv0-dispatch", command: "/opt/zcode bin", args: ["--x"], env: { A: "b c" } } }, { shellDialect: "posix" }));
digest("native none", prelude.buildEmbeddedSearchPreludeContent({ kind: "embedded-search", backend: { kind: "native-binaries", findCommand: "bfs", grepCommand: "/u/ugrep", rgCommand: "/u/rg" } }, {}));
digest("internal off", prelude.buildEmbeddedSearchPreludeContent({ kind: "embedded-search", findAndGrepEnabled: false, backend: { kind: "internal-cli", command: "zc" } }, {}));
digest("native git-bash", prelude.buildEmbeddedSearchPreludeContent({ kind: "embedded-search", backend: { kind: "native-binaries", findCommand: "C:\\b\\bfs.exe", grepCommand: "C:\\b\\ugrep.exe", rgCommand: "rg" } }, { shellDialect: "git-bash" }));
digest("native cmd", prelude.buildEmbeddedSearchPreludeContent({ kind: "embedded-search", backend: { kind: "native-binaries", findCommand: "bfs", grepCommand: "g", rgCommand: "r" } }, { shellDialect: "cmd" }));

for (const kind of ["zsh", "bash", "sh"] as const)
  for (const exists of [true, false])
    digest(`script ${kind} ${exists}`, snap.buildShellInitSnapshotCreationScript({ configExists: exists, configPath: "/h/.rc \"$x`", pathValue: "/a:/b c:it's", shellKind: kind, snapshotPath: "/r/shell-snapshots/s.sh" }));
