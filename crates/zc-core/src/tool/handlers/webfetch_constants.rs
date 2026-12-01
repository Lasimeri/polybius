//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/webfetch-constants.ts`: the limits of
//! WebFetch.

/// The tool's name.
pub const WEBFETCH_TOOL_NAME: &str = "WebFetch";
/// The time one request may take.
pub const DEFAULT_WEBFETCH_TIMEOUT_MS: i64 = 60_000;
/// The longest URL.
pub const MAX_WEBFETCH_URL_CHARS: usize = 2_000;
/// The largest response body.
pub const MAX_WEBFETCH_RESPONSE_BYTES: i64 = 10 * 1024 * 1024;
/// The most characters of page content the processing model gets.
pub const MAX_MODEL_INPUT_CHARS: usize = 100_000;
/// The largest result the model reads.
pub const MAX_WEBFETCH_MODEL_BYTES: i64 = 100_000;
/// How long a fetched page stays cached.
pub const CACHE_TTL_MS: i64 = 15 * 60 * 1000;
/// The size of the page cache.
pub const CACHE_MAX_BYTES: usize = 50 * 1024 * 1024;
/// The redirects followed on the same host.
pub const MAX_REDIRECTS: usize = 10;
/// The `User-Agent` of a request.
pub const WEBFETCH_USER_AGENT: &str = "ZCode-WebFetch/0.1 (+https://zcode.ai; coding-agent-cli)";
