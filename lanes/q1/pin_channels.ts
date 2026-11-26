// Pins the channel name objects of channels.ts: SHA-256 over "object\tkey\tvalue\n" rows in
// declaration order, plus the row count per object.
import { createHash } from "node:crypto";
import * as channels from "/path/to/polybius-dev/ref/ZCodium-build/packages/shared/src/channels.ts";

const objects = [
  "ServiceChannels",
  "PlatformChannels",
  "EmbeddedBrowserWebviewChannels",
  "CodingPlanWebviewChannels",
  "PluginSandboxChannels",
  "InternalChannels",
  "HostMessageTypes",
  "HostResponseTypes",
] as const;
const hash = createHash("sha256");
const counts: string[] = [];
for (const name of objects) {
  const entries = Object.entries(channels[name] as Record<string, string>);
  counts.push(`${name}=${entries.length}`);
  for (const [key, value] of entries) hash.update(`${name}\t${key}\t${value}\n`);
}
console.log(counts.join(" "));
console.log("sha256", hash.digest("hex"));
console.log(channels.ZCODE_RPC_CLIENT_MODE_HEADER, channels.ZCODE_RPC_HOST_CAPABILITY_HEADER);
