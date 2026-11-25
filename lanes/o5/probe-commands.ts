// Lane o5 probe: commands/index.ts expansion on edge inputs.
// usage: ./x js lanes/o5/probe-commands.ts
import {
  expandCustomCommandPrompt,
  handOffCustomCommandShellBlocks,
} from "/path/to/polybius-dev/ZCodium/apps/zcode-cli/packages/contracts/src/commands/index.ts";

const metadata = {
  allowedTools: [],
  description: "d",
  disableNonInteractive: false,
  frontmatterKeys: [],
  name: "demo",
  path: "/p",
  rootPath: "/",
  scope: "project",
  skills: [],
  source: "zcode",
};
const cases: [string, string][] = [
  ["Run $ARGUMENTS now", "cost $$5"],
  ["A $0 B $01 C $10", "x y"],
  ["a!`x`", ""],
  ["```!   ```", ""],
  ["```!``` !`b`", ""],
  ["x\n!`echo ${ZCODE_PLUGIN_NAME:-a} $ZCODE_PLUGIN_ID_X ${!CLAUDE_SKILL_DIR}`", ""],
  ["!`unterminated", ""],
  ["```!unterminated", ""],
];
for (const [content, args] of cases) {
  const command = { metadata, content, bytesRead: 0, sizeBytes: 0, truncated: false };
  console.log(JSON.stringify([content, args, expandCustomCommandPrompt({ args, command })]));
}
console.log(
  JSON.stringify(
    handOffCustomCommandShellBlocks("!`a $ZCODE_PLUGIN_NAME ${ZCODE_PLUGIN_NAME} $ZCODE_PLUGIN_NAME`", {
      metadata: { name: "n", scope: "s", source: "o", plugin: { dataPath: "", id: "i", name: "", rootPath: "r" } },
    }),
  ),
);
