// Prints what the original zcode-builtin-cache-paths.ts answers for the cases pinned in
// crates/zc-provider-node/src/zcode_builtin_cache_paths.rs. Run: ./x js lanes/s04/probe_paths.ts
import { join } from "node:path";
import {
  createZCodeBuiltinEndpointKey,
  normalizeZCodeBuiltinEndpointOrigin,
  resolveZCodeBuiltinCachePaths,
} from "/path/to/polybius-dev/ZCodium/packages/provider-node/src/zcode-builtin-cache-paths.ts";

const show = (label: string, run: () => unknown) => {
  try {
    console.log(label, "->", JSON.stringify(run()));
  } catch (error) {
    console.log(label, "-> THROWS", (error as Error).constructor.name, JSON.stringify((error as Error).message));
  }
};

for (const origin of [
  "https://api.z.ai",
  "  https://API.Z.AI:443/path?x=1#h  ",
  "http://localhost:8080/",
  "http://127.0.0.1:80",
  "https://[::1]:8443/x",
  "ftp://example.com",
  "file:///tmp/x",
  "mailto:a@b.c",
  "",
  "   ",
  "not a url",
  "example.com",
]) {
  show(`origin ${JSON.stringify(origin)}`, () => normalizeZCodeBuiltinEndpointOrigin(origin));
}
for (const origin of ["https://api.z.ai", "http://localhost:8080", "HTTPS://API.Z.AI:443/other"]) {
  show(`key ${origin}`, () => createZCodeBuiltinEndpointKey(origin));
}
const options = {
  environmentConfigRoot: "/home/u/.zcode/",
  platform: "linux-x86_64",
  appVersion: "1.2.3",
  zcodeEndpointOrigin: "https://api.z.ai",
};
show("paths", () => resolveZCodeBuiltinCachePaths(options));
show("paths dotted root", () =>
  resolveZCodeBuiltinCachePaths({ ...options, environmentConfigRoot: "/a/./b/../c//d" }),
);
show("paths relative root", () =>
  resolveZCodeBuiltinCachePaths({ ...options, environmentConfigRoot: "rel/../.." }),
);
show("paths empty root", () =>
  resolveZCodeBuiltinCachePaths({ ...options, environmentConfigRoot: "" }),
);
for (const bad of ["", " ", ".", "..", "a/b", "a\\b", " ok "]) {
  show(`platform ${JSON.stringify(bad)}`, () =>
    resolveZCodeBuiltinCachePaths({ ...options, platform: bad }),
  );
}
show("version bad", () => resolveZCodeBuiltinCachePaths({ ...options, appVersion: "1/2" }));
show("endpoint bad", () => resolveZCodeBuiltinCachePaths({ ...options, zcodeEndpointOrigin: "x" }));
for (const parts of [
  ["/a/b/", "runtime"],
  ["", "runtime"],
  ["", ""],
  ["/", ""],
  ["a", "..", ".."],
  ["/..", "x"],
  ["a//b/", "c/"],
]) {
  show(`join ${JSON.stringify(parts)}`, () => join(...parts));
}
