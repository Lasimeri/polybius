// What the original decides for command lines where unbash stops parsing early (a token that
// cannot start or continue a command in command position ends the script without an error).
// Run: ./x js lanes/t2/early_stop_probe.ts
const H = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/tool/handlers";
const { isRuntimeReadOnlyBashCommand } = await import(`${H}/bash-semantics.ts`);
const { resolveBashPermissionCapability } = await import(`${H}/bash.ts`);
const { matchDangerousCommand } = await import(`${H}/guarded/command.ts`);
const RM = "r" + "m";
for (const command of [
  `ls; toString; ${RM} -f x`,
  `ls; valueOf; ${RM} -rf build`,
  `ls; fi; ${RM} -f x`,
  `cat f; done; ${RM} -rf build`,
  `ls }; ${RM} -f x`,
  `ls; ) ${RM} -f x`,
]) {
  const capability = resolveBashPermissionCapability({ command }, { mode: "build" });
  const guarded = matchDangerousCommand(command, "posix");
  console.log(JSON.stringify(command), "readOnly", isRuntimeReadOnlyBashCommand(command), "capability", JSON.stringify(capability ?? null), "guarded", JSON.stringify(guarded));
}
