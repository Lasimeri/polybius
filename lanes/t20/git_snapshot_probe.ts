// What the original's resolveGitSnapshot answers for fixed scratch repositories.
// Run: HOME=$PWD/lanes/t20/scratch/home ./x js lanes/t20/git_snapshot_probe.ts
// The Rust test (crates/zc-adapters/src/context/git_snapshot.rs) builds the same repositories.
import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync, existsSync, renameSync } from "node:fs";
import { join, dirname } from "node:path";
import { resolveGitSnapshot } from "/path/to/polybius-dev/Source_Examples/ZCodium/apps/zcode-cli/packages/adapters/src/context/git-snapshot.ts";

const base = join(process.cwd(), "lanes/t20/scratch");
let root = join(base, "git");
if (existsSync(root)) {
  renameSync(root, join(base, `git-old-${Date.now()}`));
}
mkdirSync(root, { recursive: true });
process.env.GIT_CEILING_DIRECTORIES = root;

function git(dir: string, args: string[]) {
  execFileSync("git", ["-c", "init.defaultBranch=main", "-c", "commit.gpgsign=false", ...args], {
    cwd: dir,
    env: {
      ...process.env,
      GIT_AUTHOR_NAME: "Probe Author",
      GIT_AUTHOR_EMAIL: "probe@example.invalid",
      GIT_COMMITTER_NAME: "Probe Author",
      GIT_COMMITTER_EMAIL: "probe@example.invalid",
      GIT_AUTHOR_DATE: "2026-01-02T03:04:05Z",
      GIT_COMMITTER_DATE: "2026-01-02T03:04:05Z",
      GIT_CONFIG_NOSYSTEM: "1",
    },
  });
}
function write(path: string, content: string) {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, content);
}
function ascii(s: string): string {
  return s.replace(/[\u0080-\uffff]/g, (c) => "\\u" + c.charCodeAt(0).toString(16).padStart(4, "0"));
}
async function row(name: string, dir: string) {
  const snapshot = await resolveGitSnapshot(dir);
  console.log(`${name}\t${ascii(JSON.stringify(snapshot))}`);
}

const plain = join(root, "plain");
mkdirSync(plain);
await row("not a repository", plain);

const empty = join(root, "empty");
mkdirSync(empty);
git(empty, ["init", "-q"]);
await row("empty repository", empty);

const repo = join(root, "repo");
mkdirSync(repo);
git(repo, ["init", "-q"]);
git(repo, ["config", "user.name", "Probe User"]);
for (let n = 1; n <= 7; n++) {
  write(join(repo, "a.txt"), `line ${n}\n`);
  git(repo, ["add", "a.txt"]);
  git(repo, ["commit", "-q", "-m", `commit ${n}`]);
}
await row("clean, 7 commits", repo);

write(join(repo, "a.txt"), "changed\n");
write(join(repo, "new file.txt"), "x\n");
await row("dirty", repo);

git(repo, ["update-ref", "refs/remotes/origin/master", "HEAD"]);
await row("origin/master only", repo);

git(repo, ["update-ref", "refs/remotes/origin/trunk", "HEAD"]);
git(repo, ["symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/trunk"]);
git(repo, ["checkout", "-q", "-b", "feature/x"]);
await row("origin HEAD trunk, branch feature/x", repo);

const wide = join(root, "wide");
mkdirSync(wide);
git(wide, ["init", "-q"]);
for (let n = 0; n < 80; n++) {
  write(join(wide, `untracked-file-with-a-long-name-${String(n).padStart(3, "0")}.txt`), "y\n");
}
await row("status over 2000 chars", wide);
await row("subdirectory", join(repo, "sub-missing-is-cwd-error"));
