// Lane t18 run 12 item 3 (WebFetch): whether the original's WebFetch egress guard refuses a
// loopback URL (the scenario's page server on 127.0.0.1). The real guard module of the built
// copy, called with the URLs below; printed: each URL and the error message or `allowed`.
// Run: ./x js lanes/t18/webfetch_loopback_probe.ts
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { assertWebFetchLiteralEgress } = await import(`${R}/core/src/tool/handlers/webfetch-egress-guard.ts`);
for (const url of ["http://127.0.0.1:8080/page", "http://localhost:8080/page", "http://[::1]/page", "https://example.com/page"]) {
  try {
    assertWebFetchLiteralEgress(new URL(url));
    console.log(url, "allowed");
  } catch (error) {
    console.log(url, "refused:", String((error as Error).message));
  }
}
