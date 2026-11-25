// Pins compareCompatibilityVersions (localeCompare of prerelease identifiers) for
// crates/zc-shared/src/source_server/compatibility.rs.
import {
  compareCompatibilityVersions,
  evaluateSourceServerCompatibility,
} from "/path/to/polybius-dev/ref/ZCodium-build/packages/shared/src/source-server/compatibility.ts";

const pairs: Array<[string, string]> = [
  ["1.0.0-alpha", "1.0.0-Beta"],
  ["1.0.0-a", "1.0.0-A"],
  ["1.0.0-A", "1.0.0-a"],
  ["1.0.0-rc-1", "1.0.0-rc1"],
  ["1.0.0-a-b", "1.0.0-ab"],
  ["1.0.0-Zeta", "1.0.0-alpha"],
  ["1.0.0-x1", "1.0.0-x10"],
  ["1.0.0-x9", "1.0.0-x10"],
  ["1.0.0-1", "1.0.0-alpha"],
  ["1.0.0-alpha.1", "1.0.0-alpha"],
  ["1.0.0-alpha.2", "1.0.0-alpha.10"],
  ["1.0.0", "1.0.0-rc.1"],
  ["v3.17.0+build.5", "3.17.0"],
  ["3.16.3", "3.17.0"],
  ["10.0.0", "9.9.9"],
  ["1.0.0-ab", "1.0.0-aB"],
  ["1.0.0-a-", "1.0.0-a"],
  ["1.0.0--", "1.0.0-0"],
];
for (const [left, right] of pairs) {
  console.log(JSON.stringify([left, right, Math.sign(compareCompatibilityVersions(left, right))]));
}
try {
  compareCompatibilityVersions("1.0", "1.0.0");
} catch (error) {
  console.log(JSON.stringify((error as Error).message));
}
console.log(
  JSON.stringify(
    evaluateSourceServerCompatibility(
      { schemaVersion: 1, productVersion: "3.17.0", minCompatibleVersion: "3.16.0" },
      { schemaVersion: 1, productVersion: "3.15.9", minCompatibleVersion: "3.10.0" },
    ),
  ),
);
console.log(
  JSON.stringify(
    evaluateSourceServerCompatibility(
      { schemaVersion: 1, productVersion: "3.16.1", minCompatibleVersion: "3.16.0" },
      { schemaVersion: 1, productVersion: "3.17.0", minCompatibleVersion: "3.16.0" },
    ),
  ),
);
