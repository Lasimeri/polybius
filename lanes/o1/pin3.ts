// Pins the URL behaviour of the original TypeScript for lane o1 tests.
const S = "/path/to/polybius-dev/ZCodium/packages/shared/src";
const { sanitizeNetworkCaptureUrl } = await import(`${S}/networkCapture.ts`);
const rewards = await import(`${S}/rewardsEmbedded.ts`);
const policy = await import(`${S}/officialPlatformPolicy.ts`);
const endpoint = await import(`${S}/zcodeEndpoint.ts`);
const release = await import(`${S}/source-server/release.ts`);

const log = (label: string, value: unknown) => console.log(label, JSON.stringify(value));

for (const v of [
  "https://user:pw@example.com/a/b?token=abc&x=1&token=def#frag",
  "wss://h.example/ws?a=1",
  "ftp://example.com/x",
  "not a url",
  "http://example.com/?",
  "http://example.com/p?q=%20a+b&q",
  "https://例子.com/路径?键=值",
]) log("cap " + v, sanitizeNetworkCaptureUrl(v) ?? null);

for (const v of [
  "https://zcode.z.ai/cn/rewards?embedded=app",
  "https://zcode.z.ai/en/rewards/?embedded=app&theme=x",
  "https://zcode.z.ai/en/rewards?embedded=no",
  "https://u@zcode.z.ai/en/rewards?embedded=app",
  "http://localhost:3000/en/rewards?embedded=app",
  "http://127.0.0.1:9/cn/rewards?embedded=app",
]) log("rw " + v, [rewards.isTrustedRewardsUrl(v), rewards.isTrustedRewardsUrl(v, { dev: true }), rewards.isTrustedRewardsUrl(v, { e2e: true })]);
log("rwb", rewards.buildRewardsUrl("http://localhost:3000/x", "zh-CN", "zai-light"));
log("rwo", [rewards.resolveRewardsOrigin({ env: "test", dev: true, override: "http://localhost:3000/abc" }), rewards.resolveRewardsOrigin({ env: "production", override: "http://evil.example" }), rewards.resolveRewardsOrigin({ env: "test", override: "::" })]);

for (const v of [
  "https://zcode.z.ai/api/v1/plugin/list",
  "https://cdn-zcode.z.ai/x",
  "https://zcode.z.ai/api/v1/client/claim",
  "https://zcode.z.ai/api/v1/client/config",
  "https://zcode.z.ai/share/abc",
  "https://zcode.z.ai/api/v1/off-peak/x",
  "https://ZCODE.Z.AI./api/v1/feedback",
  "https://example.com/api/v1/plugin",
  "https://a.zcode.z.ai/unknown",
  "garbage",
]) log("pol " + v, [policy.isOfficialPlatformUrl(v), policy.resolveOfficialServiceForUrl(v), policy.shouldBlockOfficialPlatformUrl(v)]);
policy.setOfficialServiceSwitches({ marketplace: true });
log("pol-on", [policy.shouldBlockOfficialPlatformUrl("https://cdn-zcode.z.ai/x"), policy.shouldBlockOfficialPlatformUrl("https://zcode.z.ai/api/v1/client/x")]);
try { policy.assertOfficialPlatformAccessible("https://zcode.z.ai/api/v1/client/x"); } catch (e) { log("pol-err1", (e as Error).message); }
try { policy.assertOfficialPlatformAccessible("https://zcode.z.ai/api/v1/mcp"); } catch (e) { log("pol-err2", (e as Error).message); }
try { policy.assertOfficialPlatformAccessible("https://zcode.z.ai/zzz"); } catch (e) { log("pol-err3", (e as Error).message); }
log("pol-env", [policy.buildOfficialServiceEnvPatch({ clientConfig: true }), policy.readOfficialServiceSwitchesFromEnv({ ZCODIUM_ENABLE_OFFICIAL_MARKETPLACE: " 1 " })]);

log("ep-relay", [endpoint.resolveWebRemoteControlRelayWsUrl({ endpointOrigin: "https://h.example:8443/x" }), endpoint.resolveWebRemoteControlRelayWsUrl({})]);
log("ep-rw", [
  endpoint.rewriteZCodeEndpointUrl("https://zcode.z.ai/api/v1/a%20b?x=1#f", "http://localhost:3030/x"),
  endpoint.rewriteZCodeEndpointUrl("https://other.example/a", "http://localhost:3030"),
  endpoint.rewriteZCodeEndpointUrl("nope", "http://localhost:3030"),
  endpoint.rewriteZCodeEndpointUrl("https://zcode.z.ai/a", "https://zcode.z.ai/"),
]);
log("ep-trust", [endpoint.isTrustedCodingPlanWebviewOrigin("http://localhost:3000/x"), endpoint.isTrustedCodingPlanWebviewOrigin("http://127.0.0.1:5"), endpoint.isTrustedCodingPlanWebviewOrigin("http://127.0.0.1:5", { e2eStoreBridgeEnabled: true }), endpoint.isTrustedCodingPlanWebviewOrigin("http://[::1]:5", { e2eStoreBridgeEnabled: true })]);
try { endpoint.normalizeZCodeEndpointOrigin("file:///tmp"); } catch (e) { log("ep-err", (e as Error).message); }
try { endpoint.normalizeZCodeEndpointOrigin("  "); } catch (e) { log("ep-err2", (e as Error).message); }
try { endpoint.normalizeZCodeEndpointOrigin("::"); } catch (e) { log("ep-err3", [(e as Error).name, (e as Error).message]); }

for (const v of ["https://mirror.example/", "https://u@mirror.example", "https://m.example/?q", "https://m.example/#x", "ftp://m.example", " http://m.example/a "]) {
  const r = release.remoteRuntimeAssetSettingsSchema.safeParse({ mode: "online", baseUrl: v });
  log("rel " + v, r.success ? r.data : r.error.issues.map((i: { message: string }) => i.message));
}
