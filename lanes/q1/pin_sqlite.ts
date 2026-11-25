// Pins values for crates/zc-shared/src/sqlite_migrations/{legacy,table_snapshot}.rs.
import { createHash } from "node:crypto";
import { SESSION_DATABASE_IDENTITY_MIGRATION } from "/path/to/polybius-dev/ref/ZCodium-build/packages/shared/src/sqlite-migrations/legacy.ts";
import { contentHash } from "/path/to/polybius-dev/ref/ZCodium-build/packages/shared/src/sqlite-migrations/table-snapshot.ts";

console.log(JSON.stringify(SESSION_DATABASE_IDENTITY_MIGRATION.sql));
console.log(
  createHash("sha256").update(SESSION_DATABASE_IDENTITY_MIGRATION.sql.trim()).digest("hex"),
);
console.log(createHash("sha256").update("update session set title='migrated'").digest("hex"));
console.log(
  contentHash([
    ["s", "original", 1n, null, 1.5, new Uint8Array([0, 1, 255])],
    ["\u{1F600}", "b", 2n, null, 2, new Uint8Array([])],
    ["�", "a", -3n, null, 0.1, new Uint8Array([16])],
  ]),
);
console.log(contentHash([]));
