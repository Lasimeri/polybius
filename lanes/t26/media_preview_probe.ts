// Rows of packages/services/src/media-preview/mediaPreview.ts, under bun.
//
//   HOME=$PWD/lanes/t26/scratch/home ./x js lanes/t26/media_preview_probe.ts          the small run
//   HOME=$PWD/lanes/t26/scratch/home ./x js lanes/t26/media_preview_probe.ts record   the record
//
// The file service and the caller's two functions are doubles that are HANDED IN, so no module is
// doubled. No file is read but the original's own code, none is written but the record. Every path,
// size and content is invented. `calls` holds every call of a double, in order.
import { existsSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const out = fileURLToPath(new URL("./media_preview_probe.out", import.meta.url));
const packages = new URL("../../../ref/ZCodium-build/packages/", import.meta.url);
const original = await import(
  new URL("services/src/media-preview/mediaPreview.ts", packages).href
);

type Outcome = { answer: unknown } | { error: string };
type Case = {
  name: string;
  path?: string;
  expectedKind?: "video" | "audio";
  stat?: Outcome;
  authorize?: Outcome;
  address?: Outcome;
  read?: Outcome;
  inlineMaxBytes?: number;
};

const MIB8 = 8 * 1024 * 1024;
const file = (size: number): Outcome => ({ answer: { path: "stat-path", type: "file", size } });
const authorized: Outcome = { answer: "/canonical/clip.mp4" };
const address: Outcome = { answer: "invented:one" };

const cases: Case[] = [
  { name: "local address, video", authorize: authorized, address },
  {
    name: "local address, audio",
    path: "/invented/song.mp3",
    expectedKind: "audio",
    authorize: { answer: "/canonical/song.mp3" },
    address,
  },
  { name: "inline, video" },
  { name: "inline, audio", path: "/invented/song.wav", expectedKind: "audio" },
  { name: "an extension in capitals", path: "/invented/CLIP.MP4" },
  { name: "no format", path: "/invented/notes.txt", authorize: authorized, address },
  { name: "no extension", path: "/invented/clip" },
  { name: "an empty path", path: "" },
  { name: "the wrong kind", expectedKind: "audio", authorize: authorized, address },
  {
    name: "a directory",
    stat: { answer: { path: "stat-path", type: "directory", size: 7 } },
    authorize: authorized,
    address,
  },
  { name: "a stat without a size", stat: { answer: { path: "stat-path", type: "file" } } },
  { name: "authorize alone", authorize: authorized },
  { name: "address alone", address },
  { name: "below the limit", stat: file(9), inlineMaxBytes: 10 },
  { name: "at the limit", stat: file(10), inlineMaxBytes: 10 },
  { name: "above the limit", stat: file(11), inlineMaxBytes: 10 },
  {
    name: "above the limit, local address",
    stat: file(11),
    inlineMaxBytes: 10,
    authorize: authorized,
    address,
  },
  { name: "limit 0, an empty file", stat: file(0), inlineMaxBytes: 0 },
  { name: "limit 0, one byte", stat: file(1), inlineMaxBytes: 0 },
  { name: "no limit given, 8 MiB", stat: file(MIB8) },
  { name: "no limit given, 8 MiB and one", stat: file(MIB8 + 1) },
  {
    name: "the read differs from the stat and the format",
    read: {
      answer: {
        path: "read-path",
        mediaType: "video/invented",
        dataBase64: "AAECAw==",
        totalBytes: 4,
      },
    },
  },
  { name: "the stat fails", stat: { error: "stat failed" } },
  {
    name: "the stat fails in front of an authorize that refuses",
    stat: { error: "stat failed" },
    authorize: { error: "authorize refused" },
    address,
  },
  { name: "authorize refuses", authorize: { error: "authorize refused" }, address },
  { name: "the address fails", authorize: authorized, address: { error: "address failed" } },
  { name: "the read fails", read: { error: "read failed" } },
];

function settle(outcome: Outcome): unknown {
  if ("error" in outcome) throw new Error(outcome.error);
  return outcome.answer;
}

async function run(one: Case): Promise<Record<string, unknown>> {
  const calls: unknown[][] = [];
  const input = {
    path: one.path ?? "/invented/clip.mp4",
    expectedKind: one.expectedKind ?? "video",
    stat: one.stat ?? file(12),
    read: one.read ?? {
      answer: { path: "read-path", mediaType: "read/type", dataBase64: "AAEC", totalBytes: 3 },
    },
    ...(one.authorize ? { authorize: one.authorize } : {}),
    ...(one.address ? { address: one.address } : {}),
    ...(one.inlineMaxBytes === undefined ? {} : { inlineMaxBytes: one.inlineMaxBytes }),
  };
  const service = original.createMediaPreviewService({
    fileService: {
      async stat(params: { path: string }) {
        calls.push(["stat", params.path]);
        return settle(input.stat);
      },
      async readMediaPreview(params: { path: string; maxBytes?: number }) {
        calls.push(["read", params.path, params.maxBytes]);
        return settle(input.read);
      },
    },
    ...(input.authorize
      ? {
          authorizeLocalMediaPreviewPath: async (path: string) => {
            calls.push(["authorize", path]);
            return settle(input.authorize as Outcome);
          },
        }
      : {}),
    ...(input.address
      ? {
          createLocalMediaPreviewUrl: (path: string) => {
            calls.push(["address", path]);
            return settle(input.address as Outcome);
          },
        }
      : {}),
    ...(one.inlineMaxBytes === undefined ? {} : { inlineMaxBytes: one.inlineMaxBytes }),
  });
  let outcome: Outcome;
  try {
    outcome = {
      answer: await service.prepare({ path: input.path, expectedKind: input.expectedKind }),
    };
  } catch (error) {
    outcome = { error: (error as Error).message };
  }
  return { kind: "case", name: one.name, input, calls, ...outcome };
}

const service = original.createMediaPreviewService({ fileService: {} });
const rows: Record<string, unknown>[] = [
  { kind: "meta", engine: `bun ${process.versions.bun}`, touched: "no file, no program" },
  {
    kind: "contract",
    channelName: original.IMediaPreviewService.channelName,
    methods: Object.keys(service).sort(),
  },
];
for (const one of cases) rows.push(await run(one));

const lines = rows.map((row) => JSON.stringify(row));
const wrong = rows.filter(
  (row) => row.kind === "case" && ("answer" in row) === ("error" in row),
).length;
const names = new Set(cases.map((one) => one.name)).size;
const ascii = lines.every((line) => /^[\x20-\x7e]*$/.test(line));

if (wrong !== 0 || names !== cases.length || !ascii) {
  console.log(`STOPPED: wrong ${wrong}, names ${names} of ${cases.length}, ascii ${ascii}`);
} else if (process.argv.includes("record")) {
  if (existsSync(out)) {
    console.log("STOPPED: the record exists");
  } else {
    writeFileSync(out, `${lines.join("\n")}\n`);
    console.log(`written: ${rows.length} rows, ${cases.length} cases`);
  }
} else {
  for (const at of [0, 1, 2, 4, 7, 25]) console.log(lines[at]);
  console.log(`small run: ${rows.length} rows, ${cases.length} cases, nothing written`);
}
