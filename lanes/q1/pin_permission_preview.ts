// Pins getPermissionRequestPreview for the cases in permission_request_preview.rs tests.
import { getPermissionRequestPreview } from "/path/to/polybius-dev/ref/ZCodium-build/packages/shared/src/permission-request-preview.ts";

const cases: Array<[string | undefined, unknown]> = [
  [
    "  Run \n  bash  ",
    { rawInput: { command: " ls\r\n-la ", args: ["-x", 3, true, null, " "] }, cwd: "/w" },
  ],
  [undefined, { input: "echo hi" }],
  [
    "",
    {
      toolCall: { input: { file_path: "/w/a.ts", edits: [{ path: "/w/b.ts" }] } },
      changes: { "/w/a.ts": { type: "update" }, "/w/c.ts": { type: "delete" } },
      directory: "/ignored",
    },
  ],
  [undefined, { paths: ["1", "2", "3", "4", "5", "6", "7"] }],
  [undefined, undefined],
];
for (const [title, raw] of cases) {
  console.log(
    JSON.stringify(
      getPermissionRequestPreview({ title, description: "desc", kind: "edit", raw } as never),
    ),
  );
}
