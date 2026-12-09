// Probe (lane t10): projectToolNameForNonEmptyBoundary of runtime/methods/tool-part-persistence.ts.
import { projectToolNameForNonEmptyBoundary } from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/runtime/methods/tool-part-persistence.ts";

for (const name of ["Read", "", " \t\n", "﻿ ", " x "]) {
  console.log(JSON.stringify({ name, projection: projectToolNameForNonEmptyBoundary(name) }));
}
