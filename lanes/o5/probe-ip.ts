// Lane o5 probe: public-egress-ip.ts and image-media.ts behaviour on edge inputs.
// usage: ./x js lanes/o5/probe-ip.ts   (also runnable with node --experimental-strip-types)
import {
  getIpAddressVersion,
  getPublicEgressIpBlockReason,
  normalizeIpAddressLiteral,
} from "/path/to/polybius-dev/ZCodium/apps/zcode-cli/packages/contracts/src/network/public-egress-ip.ts";
import {
  detectImageMediaType,
  parseImageDataUrl,
} from "/path/to/polybius-dev/ZCodium/apps/zcode-cli/packages/contracts/src/model/image-media.ts";

const ips = [
  "127.0.0.1", "169.254.169.254", "::1", "fe80::1", "::ffff:7f00:1", "::ffff:a9fe:a9fe",
  "240.0.0.1", "255.255.255.255", "8.8.8.8", "2606:4700:4700::1111", "::ffff:0808:0808",
  "0.0.0.0", "::", "::ffff:0.0.0.0", "::ffff:127.0.0.1", "[::1]", "[::1].", "127.0.0.1.",
  "LOCALHOST", "FE80::1", "fe80::1%eth0", "fe80::1%25", "01.2.3.4", "1.2.3", "1.2.3.256",
  "::ffff:10.1.2.3", "::ffff:100.64.0.1", "100.127.255.255", "100.128.0.0", "172.31.0.1",
  "172.32.0.1", "192.0.0.8", "192.0.2.1", "198.19.255.255", "198.20.0.0", "224.0.0.1",
  "fc00::1", "fdff::1", "fe00::1", "febf::1", "fec0::1", "ff02::1", "64:ff9b::7f00:1",
  "::7f00:1", "::127.0.0.1", "1::", "1:2:3:4:5:6:7:8", "1:2:3:4:5:6:7:8:9", "1:2:3:4:5:6:1.2.3.4",
  "::ffff:7f00:1:1", ":::", "", "[", "]", "[]", "1.2.3.4]", "[1.2.3.4", "::FFFF:7F00:1",
  "0:0:0:0:0:ffff:7f00:1", "2001:db8::", " 127.0.0.1", "127.0.0.1 ", "١.2.3.4",
];
for (const ip of ips) {
  console.log(
    JSON.stringify([ip, normalizeIpAddressLiteral(ip), getIpAddressVersion(ip), getPublicEgressIpBlockReason(ip) ?? null]),
  );
}

const urls: [string, boolean][] = [
  ["data:image/png;base64,iVBORw0KGgo=", false],
  ["  data:IMAGE/JPG;base64,/9j/4AAQ  ", false],
  ["data:image/png;base64,QQ", false],
  ["data:image/png;base64,QQ=", false],
  ["data:image/png;base64,QQ==", false],
  ["data:image/png;base64,QUJD", false],
  ["data:image/png;base64,QUJDR", false],
  ["data:image/png;base64,QUJDR=", false],
  ["data:image/png;base64,QUJDR==", false],
  ["data:image/png;base64,QUJDRA=　", false],
  ["data:image/png;base64,QUJDRA=", false],
  ["data:image/png;base64,QUJDRA==", false],
  ["data:image/png;base64,QUJDRE=", false],
  ["data:image/png;base64,QUJDREV=", false],
  ["data:image/png;base64,QUJDRE==", false],
  ["data:image/png;base64,QUJ DRA==", false],
  ["data:image/png;base64,QUJ DRA==", true],
  ["data:image/png;base64,QUJ DRA==", true],
  ["data:image/png;base64,QUJ\nDRA==", true],
  ["data:image/svg+xml;base64,PHN2Zz4=", false],
  ["data:image/png;base64,====", false],
  ["data:image/png;base64,A===", false],
  ["data:image/png;base64,AA==", false],
  ["data:image/png;base64,_-==", false],
  ["data:image/K;base64,QQ==", false],
  ["data:image/x;base64,", false],
  ["data:text/plain;base64,QQ==", false],
];
for (const [url, ws] of urls) {
  const parsed = parseImageDataUrl(url, { allowWhitespace: ws });
  console.log(
    JSON.stringify([url, ws, parsed ? { ...parsed, data: Array.from(parsed.data) } : null]),
  );
}
const magic = [
  [0x89, 0x50, 0x4e, 0x47], [0xff, 0xd8, 0xff], [0x47, 0x49, 0x46],
  [0x52, 0x49, 0x46, 0x46, 0, 0, 0, 0, 0x57, 0x45, 0x42, 0x50], [0x52, 0x49, 0x46, 0x46], [0x89, 0x50],
];
for (const bytes of magic) {
  console.log(JSON.stringify([bytes, detectImageMediaType(new Uint8Array(bytes)) ?? null]));
}
console.log(JSON.stringify((1767225600000).toString(36)));
