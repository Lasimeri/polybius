// resolveBashPermissionCapability of the original in guarded and build mode for the commands
// of bash.rs's capability test (and of the screen tests in crates/polybius/tests/bash_tool.rs).
// Run: ./x js lanes/t2/capability_probe.ts
const H = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/tool/handlers";
const { resolveBashPermissionCapability } = await import(`${H}/bash.ts`);
const commands = [
  "rm -rf \"x\"", "cd x && rm -rf y", "x=1 rm -rf y", "r''m -rf x", "git push origin '+main'", "/sbin/mkfs.ext4 \"/dev/x\"",
  "ls | wc -l", "cat \"a b\"", "echo $HOME", "git log --oneline | head", "ls -la", "cat f | grep x", "rm x", "ls; rm -rf y",
  "rm -rf 'unterminated", "echo 'unterminated", "(rm -rf x)", "ls; valueOf; rm -rf build",
];
for (const mode of ["guarded", "build"]) {
  for (const command of commands) {
    const c = resolveBashPermissionCapability({ command }, { mode });
    console.log(mode, JSON.stringify(command), c ? (c.userApprovalRule ?? (c.readOnly ? "readOnly" : JSON.stringify(c))) : "none");
  }
}
