// Pins localeCompare order and passthrough output of runtimeEnv.ts for lane o1 tests.
import { buildZCodeToolEnvPassthroughEnv, readZCodeToolEnvPassthroughEnv, shouldCaptureZCodeToolEnvPassthroughKey } from "/path/to/polybius-dev/ZCodium/packages/shared/src/runtimeEnv.ts";

const keys = ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY", "NODE_EXTRA_CA_CERTS", "SSL_CERT_FILE", "SSL_CERT_DIR", "REQUESTS_CA_BUNDLE", "CURL_CA_BUNDLE", "GIT_SSL_CAINFO", "npm_config_proxy", "npm_config_ca", "NPM_CONFIG_CAFILE", "yarn_https_proxy", "pnpm_no_proxy", "http_proxy", "Http_Proxy", "a_b", "ab", "a1", "A_B", "aB", "Ab"];
console.log(JSON.stringify([...keys].sort((a, b) => a.localeCompare(b))));
const env: Record<string, string> = {};
for (const k of keys) env[k] = "v-" + k;
env.PATH = "/bin";
env.OTEL_SERVICE_NAME = "x";
env.ZCODE_CUA_PERMISSION_BROKER_SOCKET = "s";
console.log(JSON.stringify(buildZCodeToolEnvPassthroughEnv(env)));
console.log(JSON.stringify(readZCodeToolEnvPassthroughEnv({ ZCODE_TOOL_ENV_PASSTHROUGH_JSON: JSON.stringify({ HTTP_PROXY: "p", "9X": "y", PATH: "z", npm_config_ca: 3, no_proxy: "n" }) })));
console.log(JSON.stringify(["a_b", "NODE_ENV", "OTEL_X", "npm_config_https_proxy"].map(shouldCaptureZCodeToolEnvPassthroughKey)));
