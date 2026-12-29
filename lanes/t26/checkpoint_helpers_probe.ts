// Rows of the pure functions of packages/services/src/git/repo/gitCheckpointHelpers.ts, over texts in
// memory alone. No program is started, nothing is opened but the record.
// `removeFileIfExists` is NOT called: it deletes with force and recursive, and no probe runs it.
//
//   HOME=$PWD/lanes/t26/scratch/home ./x js lanes/t26/checkpoint_helpers_probe.ts small
//   HOME=$PWD/lanes/t26/scratch/home ./x js lanes/t26/checkpoint_helpers_probe.ts record
//
// Every path, id and name in it is INVENTED.
import { existsSync, writeFileSync } from "node:fs";

const PACKAGES = "/path/to/polybius-dev/ref/ZCodium-build/packages";
const helpers = await import(`${PACKAGES}/services/src/git/repo/gitCheckpointHelpers.ts`);

type Row = Record<string, unknown>;
const rows: Row[] = [];
const PAIR = "\ud834\udd1e";
const z = (...records: string[]): string => records.map((record) => `${record}\0`).join("");

const nameStatus = (stdout: string): void => {
  rows.push({ kind: "name-status", stdout, value: helpers.parseNameStatus(stdout) });
};
const numstat = (stdout: string): void => {
  rows.push({ kind: "numstat", stdout, value: [...helpers.parseNumstat(stdout)] });
};
const lsTree = (stdout: string): void => {
  rows.push({ kind: "ls-tree", stdout, value: [...helpers.parseLsTree(stdout)] });
};
const absolute = (root: string, path: string): void => {
  rows.push({ kind: "absolute", root, path, value: helpers.toAbsolutePath(root, path) });
};
const affected = (root: string, path: string): void => {
  rows.push({ kind: "affected", root, path, value: helpers.normalizeAffectedRepoPath(root, path) });
};
const merge = (root: string, workspace: string, status: string, stats: string): void => {
  const value = helpers.mergeCheckpointDiff({
    repoRoot: root,
    workspaceInRepoPath: workspace,
    fromCheckpointId: "from-1",
    toCheckpointId: "to-2",
    nameStatusEntries: helpers.parseNameStatus(status),
    numstat: helpers.parseNumstat(stats),
  });
  rows.push({
    kind: "merge", root, workspace, status, stats, value,
    affected: helpers.buildAffectedRepoPaths(value.files),
  });
};

const small = (): void => {
  nameStatus(z("M", "src/a.rs", "R100", "old.rs", "new.rs"));
  numstat(z("3\t1\tsrc/a.rs"));
  lsTree(z("100644 blob 0a1b2c\tsrc/a.rs"));
  absolute("/repo", "src/a.rs");
  affected("/repo", "/repo/src/a.rs");
  merge("/repo", ".", z("M", "src/a.rs"), z("3\t1\tsrc/a.rs"));
  for (const path of [".", "packages/app"]) {
    rows.push({ kind: "pathspec", path, value: helpers.getWorkspacePathspec(path) });
  }
  rows.push({
    kind: "ref", workspace: "/repo", id: "cp-1", value: helpers.getCheckpointRefName("/repo", "cp-1"),
  });
  rows.push({ kind: "env", index: "/scratch/index", value: helpers.buildCheckpointEnv("/scratch/index") });
};

const record = (): void => {
  small();
  const names = [
    "a", "dir/b", "with blank", "tab\tin", "line\nbreak", "a\\b", "dir\\x/y", "\\lead", "end\\",
    "\u00fcber", PAIR, "-", "*", ":(top)x", "\"q\"", "./a", "/a", "a//b", "a/", "../up", "a/../b",
  ];
  for (const status of ["A", "D", "M", "T", "U", "X", "a", "M100", "DU", " A", "C75", "R100", "R", "C"]) {
    nameStatus(z(status, "one", "two", "M", "three"));
    nameStatus(z(status, "one", "two"));
    nameStatus(z(status, "one"));
    nameStatus(z(status));
  }
  for (const name of names) {
    nameStatus(z("M", name));
    nameStatus(z("R090", name, `new-${name}`));
    nameStatus(z("C075", name, `new-${name}`));
  }
  for (const stdout of ["", "\0", "\0\0M\0\0a\0", "M\0a", "M\ta\0", "R1\0a\0b", "R1\0\0a\0b\0M\0c\0"]) {
    nameStatus(stdout);
  }
  const numbers = [
    "0", "1", "007", "-", "", " 12", "12 ", "+4", "12abc", "abc", "1.9", "1e3", "0x1f", "--", "-5", "-0",
    "4294967296", "9007199254740991",
  ];
  for (const number of numbers) {
    numstat(z(`${number}\t2\ta`));
    numstat(z(`2\t${number}\ta`));
  }
  for (const name of names) {
    numstat(z(`1\t2\t${name}`));
    numstat(z("1\t2\t", name, `new-${name}`));
  }
  numstat(z("1\t2\t", "old", "new", "3\t4\tnext"));
  numstat(z("1\t2\t", "old"));
  numstat(z("1\t2\t"));
  numstat(z("1\t2\ta", "3\t4\ta"));
  numstat(z("1\t2\ta", "5\t6\t", "a", "b"));
  numstat(z("-\t-\t", "old", "new"));
  for (const stdout of ["", "\0", "1\t2\0", "1\0", "1 2 a\0", "1\t2\ta", "1\t2\ta\n"]) numstat(stdout);

  for (const name of names) lsTree(z(`100755 blob ffee\t${name}`));
  lsTree(z("120000 blob aa\tlink", "160000 commit bb\tsub", "040000 tree cc\tdir"));
  lsTree(z("100644 blob aa\ta", "100755 blob bb\ta"));
  for (const header of ["", "100644", "100644 blob", "100644 blob ", "a b c d", "100644  blob cc", "  "]) {
    lsTree(z(`${header}\ta`));
  }
  for (const stdout of ["", "\0", "100644 blob aa\0", "100644 blob aa\t\0", "\t\t\0", "100644 blob aa\ta"]) {
    lsTree(stdout);
  }

  for (const root of ["/repo", "/repo/", "/", "/a/../repo", "/with blank"]) {
    for (const path of [...names, "", ".", "..", "a/./b", "a/..", "...", ".hidden", "a/.."]) {
      absolute(root, path);
    }
  }
  for (const root of ["/repo", "/repo/", "/"]) {
    for (const path of [
      ...names, "", "/repo", "/repo/", "/repo/x", "/repo/dir/x", "/repo//x", "/repository/x", "/repo-2/x",
      "/x/repo/y", "/repo/repo/x", "/repo/x/repo/y", "/other/x", "/repo/a\\b", "repo/x", "/",
    ]) {
      affected(root, path);
    }
  }

  const status = z("A", "app/new", "D", "app/gone", "M", "other/m", "R100", "app/old", "app/moved", "M", "app/new");
  const stats = z("5\t0\tapp/new", "0\t7\tapp/gone", "2\t2\tother/m", "1\t1\t", "app/old", "app/moved");
  for (const workspace of [".", "", "app", "app/", "./app", "/app", "ap", "other", "app/new"]) {
    merge("/repo", workspace, status, stats);
    merge("/repo", workspace, status, "");
  }
  merge("/repo", ".", "", stats);
  merge("/repo", ".", z("R100", "old", "new"), z("4\t5\told"));
  merge("/repo", ".", z("C075", "kept", "copy"), z("4\t5\t", "kept", "copy"));
  merge("/repo", ".", z("D", "a\\b"), z("0\t1\ta\\b"));
  merge("/repo", ".", z("D", "../up", "M", "ok"), "");
  merge("/repo", ".", z("R100", "../up", "ok"), "");
  merge("/repo/", "app", status, stats);

  for (const path of ["", "app/", "a\\b", "./"]) {
    rows.push({ kind: "pathspec", path, value: helpers.getWorkspacePathspec(path) });
  }
  for (const [workspace, id] of [["/repo", ""], ["", "cp"], ["/repo/", "cp"], ["/\u00fcber", "a/b"]]) {
    rows.push({ kind: "ref", workspace, id, value: helpers.getCheckpointRefName(workspace, id) });
  }
  rows.push({ kind: "env", index: "", value: helpers.buildCheckpointEnv("") });
};

const ascii = (text: string): string =>
  text.replace(/[^\x20-\x7e]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);

const mode = process.argv[2];
if (mode !== "small" && mode !== "record") throw new Error("small or record");
const target = `${import.meta.dir}/checkpoint_helpers_probe${mode === "small" ? "_small" : ""}.out`;
if (existsSync(target)) throw new Error("the record stands already");
if (mode === "small") small();
else record();
const meta = {
  kind: "meta",
  runtime: `bun ${Bun.version}`,
  original: "packages/services/src/git/repo/gitCheckpointHelpers.ts",
  notRun: "removeFileIfExists",
};
writeFileSync(target, [meta, ...rows].map((row) => `${ascii(JSON.stringify(row))}\n`).join(""));
console.log(`${mode}: ${rows.length} rows and 1 meta`);
