// Pins behaviour of the original TypeScript for lane o1 tests.
import { sanitizeRemoteConnectionLog } from "/path/to/polybius-dev/ZCodium/packages/shared/src/source-server/connectionLog.ts";
import { normalizeUnknownError } from "/path/to/polybius-dev/ZCodium/packages/shared/src/errors.ts";
import { decodeCustomModelValue, encodeCustomModelValue } from "/path/to/polybius-dev/ZCodium/packages/shared/src/custom-model-value.ts";
import { parsePluginStoreOrder } from "/path/to/polybius-dev/ZCodium/packages/shared/src/pluginStoreOrder.ts";
import { crc32WireBytes, decodeWireBase64 } from "/path/to/polybius-dev/ZCodium/packages/shared/src/zcode-protocol-v4/wire-binary.ts";
import { getWebRemoteControlHeartbeatJitterMs } from "/path/to/polybius-dev/ZCodium/packages/shared/src/web-remote-relay/domain/heartbeatTiming.ts";

const log = (label: string, value: unknown) => console.log(label, JSON.stringify(value));

log("hdr1", sanitizeRemoteConnectionLog('{"cookie":[redacted],"authorization":"x"}'));
log("hdr2", sanitizeRemoteConnectionLog('"cookie": [redacted] tail'));
log("docker", sanitizeRemoteConnectionLog("connect unix:///var/run/docker.sock: Is the docker daemon running?\u001b[0m"));
for (const v of ["plain", null, 12.5, { message: "" }, { message: "undefined" }, { message: { a: 1 } }, { code: true }, { error: { x: 1 } }, { error: "text", code: 5 }]) {
  log("norm " + JSON.stringify(v), normalizeUnknownError(v));
}
log("enc1", encodeCustomModelValue("my prov"));
log("enc2", encodeCustomModelValue("p", ""));
log("enc3", encodeCustomModelValue("a:b", "vendor/model:free"));
log("enc4", encodeCustomModelValue("中", "(x)!*'~"));
for (const v of ["custom:a%3Ab:vendor%2Fmodel%3Afree", "custom:my%20prov", "custom:builtin:zai:glm:4", "custom:builtin:zai", "custom:%E0%A4%A:m", "custom:%C0%80:m", "custom:%ED%A0%80", "custom:%F0%9F%98%80", "model"]) {
  log("dec " + v, decodeCustomModelValue(v));
}
log("pso", parsePluginStoreOrder({ code: { categoryOrder: ["a"], pluginOrder: { a: ["p"], b: ["q"] } }, work: { pluginOrder: {} } }));
log("crc", [crc32WireBytes(new Uint8Array()), crc32WireBytes(new TextEncoder().encode("123456789")), crc32WireBytes(Uint8Array.of(1, 2, 3))]);
for (const v of ["", "Zg=", "Zg", "Zm9v YmFy", "Zm9v-_==", "Zg==Zg==", "//79/A=="]) log("b64 " + v, decodeWireBase64(v) ? Array.from(decodeWireBase64(v)!) : null);
for (const [b, c] of [[undefined, undefined], [3000, undefined], [10, 50], [1, 5], [NaN, undefined], [-5, 250.7], [undefined, 0], [undefined, Infinity]] as const) {
  log("jit " + String(b) + " " + String(c), getWebRemoteControlHeartbeatJitterMs(b as number | undefined, c as number | undefined));
}
