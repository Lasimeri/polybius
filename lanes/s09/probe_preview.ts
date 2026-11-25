import {
  buildConversationPreviewArtifactCandidates,
  extractConversationPreviewFileReferences,
  getConversationPreviewFileType,
  resolveConversationPreviewPath,
} from "/path/to/polybius-dev/ZCodium/packages/shared/src/conversation-preview-artifacts.ts";

const ws = "/workspace";
const paths: [string, string][] = [
  [ws, "report.pdf"],
  [ws, "./a/../b/report.pdf:12:3"],
  [ws, "../report.pdf"],
  [ws, "~/report.pdf"],
  [ws, "~\\report.pdf"],
  [ws, "file:///tmp/a%20b.pdf"],
  [ws, "FILE:///tmp/a%2Fb.pdf"],
  [ws, "file://host/share/a.pdf"],
  [ws, "file://localhost/tmp/a.pdf"],
  [ws, "file:///C:/Users/a.pdf"],
  [ws, "file:///tmp/%E4%B8%AD.pdf"],
  [ws, "file:///tmp/%E4%B8.pdf"],
  [ws, "file:///tmp/a%3Fb%23c.pdf"],
  [ws, "file:///tmp/a%2fb%3b.pdf"],
  [ws, "C:\\Users\\a.pdf"],
  [ws, "C:/Users/./x/../a.pdf"],
  [ws, "\\\\server\\share\\a.pdf"],
  [ws, "/abs//dir/./x/../a.pdf"],
  [ws, "   a.pdf!!!  "],
  [ws, ""],
  [ws, "."],
  [ws, "a/b/"],
  ["/work/space/", "x.md"],
  ["/work//space/./y/..", "x.md"],
  ["C:\\proj", "x.md"],
  ["", "x.md"],
];
for (const [w, p] of paths) {
  console.log(JSON.stringify(["resolve", w, p, resolveConversationPreviewPath(w, p)]));
}
for (const p of [
  "a.MD",
  "a.HTM",
  "a.html:3",
  "a.docx.",
  "a.Mp4",
  "a.weba",
  "a.txt",
  "a.xlsx,",
  "x.pdf:1:2",
]) {
  const d = getConversationPreviewFileType(p);
  console.log(JSON.stringify(["type", p, d && [d.kind, d.mimeType, d.artifactType]]));
}
const contents = [
  "已生成 报告.md",
  "see ./out/Report.PDF and `docs/My File.docx` plus 'a b/c.xlsx:12:3'.",
  "[deck](slides.pptx) [x](<./out/a b.pdf>) [y](https://e.com/z.pdf) [bad](../x.pdf)",
  "file:///workspace/a.pdf, file:///workspace/b%20c.pdf; (file:///workspace/d.mp4)",
  'x ::zcode-file-citation{path="/workspace/a.docx" artifact_kind="document"} y',
  'x :zcode-file-citation{path="/workspace/a.docx" artifact_kind="workbook"} y',
  "::zcode-file-citation{path='out/z.mp3'} ::zcode-file-citation{nothing}",
  "a.pdf a.pdf ./a.pdf /workspace/a.pdf b.pdf",
  "路径 报告/月报.pdf，另见 数据/表格 一.xlsx。",
  "(c.mp3) c.mp3, \"d.wav\" e.opus; f.flac! g.m4a?",
  "no refs here",
  "   ",
  "end.pdf",
  "\u{1F600}x.pdf \u{1F600}`y z.pdf` [\u{1F600}](w.pdf)",
  "a.pdf:1:2:3 b.pdf:4",
  "[l](file:///workspace/a.pdf) file:///workspace/a.pdf `/workspace/a.pdf` /workspace/a.pdf",
  "README.md,index.html and LICENSE.md.",
  "~/home.pdf ~/x/y.pdf",
  "dir/sub dir/file.pdf",
].map((s) => s.replace(/\\u\{1F600\}/g, "\u{1F600}"));
for (const c of contents) {
  console.log(JSON.stringify(["refs", c, extractConversationPreviewFileReferences(c, ws)]));
}
const changes = (names: string[]) => names.map((p) => ({ path: p, state: "active" as const }));
const cases = [
  ["README.md and index.html and a.pdf", changes(["README.md", "/workspace/index.html"])],
  ["a.pdf ../b.pdf /tmp/c.pdf", undefined],
  [Array.from({ length: 20 }, (_, i) => `f${i}.pdf`).join(" "), undefined],
  ["x.md", [{ path: "x.md" }]],
  ["x.md", [{ path: "x.md", state: "active" }, { path: "./x.md", state: "reverted" }]],
] as const;
for (const [text, fileChanges] of cases) {
  console.log(
    JSON.stringify([
      "cand",
      text,
      buildConversationPreviewArtifactCandidates({
        assistantText: text,
        productTurnId: "t1",
        workspacePath: ws,
        fileChanges: fileChanges as never,
      }).map((c) => [c.artifactType, c.displayName, c.mimeType, c.previewKind, c.sourceRef, c.requiresFileChanges]),
    ]),
  );
}
