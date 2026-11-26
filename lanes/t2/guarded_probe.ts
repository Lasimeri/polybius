// What the original's guarded matcher (matchDangerousCommand) and Bash's runtime permission
// capability answer, for commands inside the simple subset of the port's interim analysis and
// for commands outside it (which the port reports as unparseable).
// Run: ./x js lanes/t2/guarded_probe.ts
const H = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/tool/handlers";
const { matchDangerousCommand } = await import(`${H}/guarded/command.ts`);
const { resolveBashPermissionCapability } = await import(`${H}/bash.ts`);

const show = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);

export const INSIDE = [
  "rm x", "rm a b", "rm -r x", "rm -rf build", "rm -rf /", "rm -fr x", "rm -r -f x", "rm -R x", "rm --recursive x",
  "rm -f x", "rm -i x", "rm --help", "rm --interactive=never x", "rm -rfx x", "rm -d x", "rm -- -r", "rm x -r",
  "rm -v -f a", "rm -I a b", "rm --no-preserve-root -r /", "rm", "rm -x", "/bin/rm -rf x", "./rm -rf x",
  "git status", "git log --oneline", "git reset --hard", "git reset --hard HEAD", "git reset --soft HEAD", "git reset --hard --soft",
  "git reset -q --hard", "git clean -fd", "git clean -n -f", "git clean -f --dry-run", "git clean -d", "git clean -x -f",
  "git push", "git push -f", "git push --force origin main", "git push origin +main", "git push --force-with-lease",
  "git push --mirror", "git push -n -f", "git push --no-force -f", "git push -f --no-force", "git push --repo=x +y",
  "git checkout .", "git checkout -- .", "git checkout -f main", "git checkout main", "git checkout ./", "git checkout :/",
  "git restore .", "git restore -S .", "git restore --staged --worktree .", "git restore file", "git stash clear",
  "git stash clear --help", "git stash list", "git worktree remove -f x", "git worktree remove x", "git worktree list",
  "git -C /r reset --hard", "git --no-pager push --force", "git -c a=b clean -f", "git --git-dir=x reset --hard",
  "git --bogus reset --hard", "git reset --bogus --hard", "git rebase -i", "git", "git -h", "git reset -h --hard",
  "find . -name x -delete", "find . -delete", "find . -name x", "find -L . -delete", "find . -maxdepth 1 -delete",
  "find . -bogus -delete", "find . -name", "find", "find . -newerct x -delete", "find -D tree . -delete",
  "dd if=a of=b", "dd --help", "dd --version", "dd", "mount", "mount -a", "umount /mnt", "mkfs /dev/x",
  "mkfs.ext4 /dev/x", "mkfs.ext4 --help", "rsync -a --delete a b", "rsync -n --delete a b", "rsync -a a b",
  "rsync --delete-after a b", "rsync --bogus --delete a b", "rsync -e ssh --delete a b",
  "sudo rm -rf x", "sudo -u root rm -rf x", "sudo -X rm -rf x", "sudo", "env rm -rf x", "env A=1 rm -rf x",
  "env -i rm -rf x", "env -u X rm -rf x", "env --bogus rm -rf x", "sudo env rm -rf x", "env sudo git push -f",
  "bash -c x", "sh x", "python3 x.py", "node x", ". x", "eval x", "ls -la", "cat x", "echo rm -rf x", "make clean",
  "tcc -run x.c", "chmod -R 777 /",
];
export const OUTSIDE = [
  "rm -rf \"build\"", "rm -rf $X", "cd x && rm -rf y", "ls | xargs rm -rf", "rm -rf *", "rm -rf ~/x", "time rm -rf x",
  "rm -rf 'a b'", "find . -exec rm {} ;", "git push origin '+main'", "x=1 rm -rf y", "echo hi > f", "(rm -rf x)",
  "rm -rf x &", "if true; then rm -rf x; fi", "rm -rf `pwd`",
];

for (const command of [...INSIDE, ...OUTSIDE]) show(`posix ${JSON.stringify(command)}`, matchDangerousCommand(command, "posix"));
for (const command of ["rm -rf x", "git push -f", "/bin/rm -rf x", "RM.EXE -rf x", "robocopy a b /MIR", "ls"]) show(`git-bash ${JSON.stringify(command)}`, matchDangerousCommand(command, "git-bash"));
for (const command of ["rm -rf x", "ls"]) show(`legacy-shell ${JSON.stringify(command)}`, matchDangerousCommand(command, "legacy-shell"));
show("long", matchDangerousCommand("rm -rf " + "x".repeat(10_000), "posix"));
for (const [command, mode] of [["rm -rf x", "guarded"], ["rm -rf x", "build"], ["ls -la", "guarded"], ["rm -rf \"x\"", "guarded"], ["git push -f", "guarded"], ["ls", "yolo"], ["rm -rf x", undefined]] as const)
  show(`capability ${JSON.stringify([command, mode ?? null])}`, resolveBashPermissionCapability({ command }, mode ? { mode } : undefined) ?? null);
show("capability no command", resolveBashPermissionCapability({}, { mode: "guarded" }) ?? null);
show("capability shell selection legacy", resolveBashPermissionCapability({ command: "rm -rf x" }, { mode: "guarded", bashShellSelection: { dialect: "legacy-shell", source: "legacy-fallback", display: { name: "system shell" } } }) ?? null);
