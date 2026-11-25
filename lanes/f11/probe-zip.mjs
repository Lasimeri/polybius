// Observes yazl (writer) and yauzl (reader) so that zc-libs zip.rs can pin the same bytes and
// the same error messages. Run: ./x js lanes/f11/probe-zip.mjs [section]
// Sections: write, read, errors (default: all).
process.env.TZ = "UTC";
// Dynamic imports: yazl computes its clamping dates when it loads, so TZ must be set first.
const yazl = (await import("yazl")).default;
const yauzl = (await import("yauzl")).default;
const zlib = (await import("node:zlib")).default;
const { Readable } = await import("node:stream");

const want = process.argv[2];
const hex = (buf) => Buffer.from(buf).toString("hex");
const section = (name) => !want || want === name;

function collect(stream) {
  return new Promise((resolve, reject) => {
    const chunks = [];
    stream.on("data", (c) => chunks.push(c));
    stream.on("end", () => resolve(Buffer.concat(chunks)));
    stream.on("error", reject);
  });
}

async function build(fill, endOptions) {
  const zip = new yazl.ZipFile();
  fill(zip);
  const done = collect(zip.outputStream);
  zip.end(endOptions);
  return done;
}

function readAll(buffer, options) {
  return new Promise((resolve) => {
    const result = { entries: [], error: null };
    yauzl.fromBuffer(buffer, { lazyEntries: true, ...options }, (error, zip) => {
      if (error) {
        result.error = error.message;
        return resolve(result);
      }
      result.comment = zip.comment;
      zip.on("error", (e) => {
        result.error = e.message;
        resolve(result);
      });
      zip.on("end", () => resolve(result));
      zip.on("entry", (entry) => {
        const record = {
          name: entry.fileName,
          method: entry.compressionMethod,
          flags: entry.generalPurposeBitFlag,
          crc: entry.crc32,
          csize: entry.compressedSize,
          usize: entry.uncompressedSize,
          attrs: entry.externalFileAttributes,
          madeBy: entry.versionMadeBy,
          needed: entry.versionNeededToExtract,
          mtime: entry.getLastModDate({ timezone: "UTC" }).toISOString(),
          extra: entry.extraFields.map((f) => `${f.id.toString(16)}:${hex(f.data)}`),
          comment: entry.fileComment,
        };
        zip.openReadStream(entry, (err, stream) => {
          if (err) {
            record.openError = err.message;
            result.entries.push(record);
            return zip.readEntry();
          }
          const chunks = [];
          stream.on("data", (c) => chunks.push(c));
          stream.on("error", (e) => {
            record.streamError = e.message;
            result.entries.push(record);
            zip.readEntry();
          });
          stream.on("end", () => {
            record.data = hex(Buffer.concat(chunks));
            result.entries.push(record);
            zip.readEntry();
          });
        });
      });
      zip.readEntry();
    });
  });
}

// Raw zip builder for archives that yazl refuses to write (hostile names, odd flags).
function rawZip(entries, { comment = "" } = {}) {
  const locals = [];
  const centrals = [];
  let offset = 0;
  for (const e of entries) {
    const name = Buffer.isBuffer(e.name) ? e.name : Buffer.from(e.name, "utf8");
    const data = Buffer.from(e.data ?? "");
    const method = e.method ?? 0;
    const stored = method === 0 ? data : zlib.deflateRawSync(data);
    const crc = e.crc ?? crc32(data);
    const csize = e.csize ?? stored.length;
    const usize = e.usize ?? data.length;
    const flags = e.flags ?? 0;
    const extra = Buffer.from(e.extra ?? "", "hex");
    const local = Buffer.alloc(30);
    local.writeUInt32LE(0x04034b50, 0);
    local.writeUInt16LE(20, 4);
    local.writeUInt16LE(flags, 6);
    local.writeUInt16LE(method, 8);
    local.writeUInt16LE(0, 10);
    local.writeUInt16LE(0x21, 12);
    local.writeUInt32LE(crc, 14);
    local.writeUInt32LE(csize, 18);
    local.writeUInt32LE(usize, 22);
    local.writeUInt16LE(name.length, 26);
    local.writeUInt16LE(0, 28);
    const localBlock = Buffer.concat([local, name, stored]);
    const central = Buffer.alloc(46);
    central.writeUInt32LE(0x02014b50, 0);
    central.writeUInt16LE((3 << 8) | 20, 4);
    central.writeUInt16LE(20, 6);
    central.writeUInt16LE(flags, 8);
    central.writeUInt16LE(method, 10);
    central.writeUInt16LE(0, 12);
    central.writeUInt16LE(0x21, 14);
    central.writeUInt32LE(crc, 16);
    central.writeUInt32LE(csize, 20);
    central.writeUInt32LE(usize, 24);
    central.writeUInt16LE(name.length, 28);
    central.writeUInt16LE(extra.length, 30);
    central.writeUInt16LE(0, 32);
    central.writeUInt16LE(0, 34);
    central.writeUInt16LE(0, 36);
    central.writeUInt32LE((e.attrs ?? 0) >>> 0, 38);
    central.writeUInt32LE(offset, 42);
    centrals.push(Buffer.concat([central, name, extra]));
    locals.push(localBlock);
    offset += localBlock.length;
  }
  const cd = Buffer.concat(centrals);
  const eocd = Buffer.alloc(22);
  const commentBuf = Buffer.from(comment, "latin1");
  eocd.writeUInt32LE(0x06054b50, 0);
  eocd.writeUInt16LE(entries.length, 8);
  eocd.writeUInt16LE(entries.length, 10);
  eocd.writeUInt32LE(cd.length, 12);
  eocd.writeUInt32LE(offset, 16);
  eocd.writeUInt16LE(commentBuf.length, 20);
  return Buffer.concat([...locals, cd, eocd, commentBuf]);
}

function crc32(buf) {
  return zlib.crc32 ? zlib.crc32(buf) : 0;
}

const when = new Date(Date.UTC(2020, 5, 15, 12, 30, 44));

if (section("write")) {
  const stored = await build(
    (zip) => {
      zip.addBuffer(Buffer.from("hello world"), "hello.txt", { mtime: when, compress: false, mode: 0o100644 });
      zip.addEmptyDirectory("dir", { mtime: when, mode: 0o40755 });
      zip.addBuffer(Buffer.from("h\u00e9llo \u2713"), "dir/b\u00e9.txt", { mtime: when, compress: false });
      zip.addBuffer(Buffer.alloc(0), "empty.txt", { mtime: when, compress: false, fileComment: "note" });
    },
    { comment: "zc" },
  );
  console.log("yazl stored    ", hex(stored));
  const dos = await build((zip) => {
    zip.addBuffer(Buffer.from("x"), "a", { mtime: when, compress: false, forceDosTimestamp: true });
  });
  console.log("yazl dos-ts    ", hex(dos));
  const deflated = await build((zip) => {
    zip.addBuffer(Buffer.from("a".repeat(200)), "z.txt", { mtime: when });
  });
  console.log("yazl deflated  ", hex(deflated));
  const streamed = await build((zip) => {
    zip.addReadStream(Readable.from([Buffer.from("streamed data")]), "s.txt", {
      mtime: when,
      compress: false,
    });
  });
  console.log("yazl streamed  ", hex(streamed));
  const zip64 = await build(
    (zip) => {
      zip.addBuffer(Buffer.from("big"), "b.bin", { mtime: when, compress: false, forceZip64Format: true });
    },
    { forceZip64Format: true },
  );
  console.log("yazl zip64     ", hex(zip64));
  const ancient = await build((zip) => {
    zip.addBuffer(Buffer.from("old"), "old.txt", { mtime: new Date(Date.UTC(1975, 0, 1)), compress: false });
  }).catch((e) => Buffer.from(`ERR ${e.message}`));
  console.log("yazl pre-1980  ", hex(ancient));
  for (const bad of ["", "/abs", "C:x", "a/../b", "dir/"]) {
    try {
      await build((zip) => zip.addBuffer(Buffer.from("x"), bad));
      console.log("yazl name", JSON.stringify(bad), "ok");
    } catch (e) {
      console.log("yazl name", JSON.stringify(bad), "ERR", e.message);
    }
  }
  try {
    await build((zip) => zip.addEmptyDirectory("d", { mode: 0x10000 }));
  } catch (e) {
    console.log("yazl mode ERR", e.message);
  }
  try {
    await build((zip) => zip.addBuffer(Buffer.from("x"), "n", { compress: true, compressionLevel: 0 }));
  } catch (e) {
    console.log("yazl compress conflict ERR", e.message);
  }
  console.log("yazl backslash name ->", JSON.stringify(await readAll(await build((zip) => zip.addBuffer(Buffer.from("x"), "a\\b.txt", { compress: false })))));
}

if (section("read")) {
  const zlibbed = await build((zip) => {
    zip.addBuffer(Buffer.from("a".repeat(200)), "z.txt", { mtime: when });
    zip.addBuffer(Buffer.from("hello world"), "hello.txt", { mtime: when, compress: false, mode: 0o100644 });
    zip.addEmptyDirectory("dir", { mtime: when, mode: 0o40755 });
  });
  console.log("read yazl zip  ", hex(zlibbed));
  console.log("read result    ", JSON.stringify(await readAll(zlibbed), null, 1));
}

if (section("errors")) {
  const good = rawZip([{ name: "a.txt", data: "hello" }]);
  console.log("good zip       ", hex(good));
  const cases = {
    "empty file": Buffer.alloc(0),
    "not a zip": Buffer.from("this is not a zip file at all, no signature"),
    "truncated eocd": good.subarray(0, good.length - 3),
    "extra trailing bytes": Buffer.concat([good, Buffer.from("junk")]),
    "name ../evil": rawZip([{ name: "../evil.txt", data: "x" }]),
    "name nested ..": rawZip([{ name: "a/../../evil.txt", data: "x" }]),
    "name absolute": rawZip([{ name: "/etc/passwd", data: "x" }]),
    "name drive": rawZip([{ name: "C:\\win\\x.txt", data: "x" }]),
    "name drive slash": rawZip([{ name: "C:/x.txt", data: "x" }]),
    "name backslash": rawZip([{ name: "a\\b.txt", data: "x" }]),
    "name backslash dotdot": rawZip([{ name: "a\\..\\b.txt", data: "x" }]),
    "stored size mismatch": rawZip([{ name: "m.txt", data: "hello", usize: 4 }]),
    "deflate ok": rawZip([{ name: "d.txt", data: "hello hello hello hello", method: 8 }]),
    "deflate usize too big": rawZip([{ name: "d.txt", data: "hello hello hello hello", method: 8, usize: 99 }]),
    "deflate usize too small": rawZip([{ name: "d.txt", data: "hello hello hello hello", method: 8, usize: 5 }]),
    "unsupported method": rawZip([{ name: "u.txt", data: "x", method: 12 }]),
    "encrypted": rawZip([{ name: "e.txt", data: "x", flags: 1, csize: 13 }]),
    "strong encryption": rawZip([{ name: "e.txt", data: "x", flags: 0x40 }]),
    "bad extra length": rawZip([{ name: "x.txt", data: "x", extra: "0a00ff00" }]),
    "cp437 name": rawZip([{ name: Buffer.from([0x82, 0x2e, 0x74, 0x78, 0x74]), data: "x" }]),
    "utf8 flag name": rawZip([{ name: "caf\u00e9.txt", data: "x", flags: 0x800 }]),
    "symlink attrs": rawZip([{ name: "l", data: "target", attrs: (0o120777 << 16) >>> 0 }]),
    "comment": rawZip([{ name: "a", data: "x" }], { comment: "hi there" }),
  };
  for (const [label, bytes] of Object.entries(cases)) {
    for (const strict of [false, true]) {
      if (strict && !label.startsWith("name backslash") && !label.startsWith("name drive")) continue;
      const result = await readAll(bytes, { strictFileNames: strict });
      const compact = {
        error: result.error,
        comment: result.comment,
        entries: result.entries.map((e) => ({
          name: e.name,
          data: e.data,
          openError: e.openError,
          streamError: e.streamError,
        })),
      };
      console.log(`${label}${strict ? " [strict]" : ""}`.padEnd(30), JSON.stringify(compact));
    }
  }
  // Does yauzl verify the crc? (It does not.)
  const badCrc = rawZip([{ name: "c.txt", data: "hello", crc: 0x12345678 }]);
  console.log("bad crc        ", JSON.stringify(await readAll(badCrc)));
  // An entry whose local header offset points outside the file.
  const overflow = Buffer.from(good);
  overflow.writeUInt32LE(0x7fffff00, good.length - 22 - (46 + 5) + 42);
  console.log("overflow       ", JSON.stringify((await readAll(overflow)).error ?? "n/a"));
}
