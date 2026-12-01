//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/webfetch-types.ts`: what a fetch
//! produced: page content (cached), a redirect to another host, or an HTTP error.

use zc_contracts::tools::webfetch::WebFetchRedirect;

/// A fetched and extracted page (`CachedFetchContent`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedFetchContent {
    /// The path of the stored raw content, when it was stored.
    pub artifact_path: Option<String>,
    /// Its URI.
    pub artifact_uri: Option<String>,
    /// The bytes of the response body.
    pub bytes: i64,
    /// The extracted text (markdown for HTML).
    pub content: String,
    /// The response's content type.
    pub content_type: String,
    /// The URL that answered.
    pub final_url: String,
    /// The redirects followed.
    pub redirects: Vec<WebFetchRedirect>,
    /// The UTF-8 bytes of `content`.
    pub size_bytes: usize,
    /// The status.
    pub status: i64,
    /// The status text.
    pub status_text: String,
}

/// A redirect to another host, returned to the model (`RedirectFetchContent`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedirectFetchContent {
    /// The URL that redirected.
    pub original_url: String,
    /// Where it redirected (credentials removed).
    pub redirect_url: String,
    /// The redirects so far, this one included.
    pub redirects: Vec<WebFetchRedirect>,
    /// The status.
    pub status: i64,
    /// The status text.
    pub status_text: String,
}

/// A response that is not a success (`HttpErrorFetchContent`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpErrorFetchContent {
    /// The URL that answered.
    pub final_url: String,
    /// The URL the model asked for.
    pub original_url: String,
    /// The redirects followed.
    pub redirects: Vec<WebFetchRedirect>,
    /// A numeric `Retry-After` of up to six digits.
    pub retry_after: Option<String>,
    /// The status.
    pub status: i64,
    /// The status text.
    pub status_text: String,
}

/// `FetchAndExtractContentResult`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchAndExtractContentResult {
    /// Page content.
    Content(CachedFetchContent),
    /// An HTTP error (`type: "http_error"`).
    HttpError(HttpErrorFetchContent),
    /// A redirect to another host (`type: "redirect"`).
    Redirect(RedirectFetchContent),
}
