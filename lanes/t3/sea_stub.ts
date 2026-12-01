// Preload for probes that load ZCodium's bootstrap under bun: bun has no `node:sea` (single
// executable applications); the bootstrap only asks `isSea()` and reads assets inside one. The
// stub answers "not a single executable application".
// Use: ./x js --preload ./lanes/t3/sea_stub.ts <probe>
import { plugin } from "bun";

plugin({
  name: "node-sea-stub",
  setup(build) {
    build.module("node:sea", () => ({
      exports: {
        isSea: () => false,
        getAsset: () => {
          throw new Error("not a single executable application");
        },
        getAssetAsBlob: () => {
          throw new Error("not a single executable application");
        },
        getRawAsset: () => {
          throw new Error("not a single executable application");
        },
      },
      loader: "object",
    }));
  },
});
