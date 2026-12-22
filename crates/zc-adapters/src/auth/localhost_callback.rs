//! Port of `apps/zcode-cli/packages/adapters/src/auth/localhost-callback.ts` (168 lines): the
//! OAuth redirect listener on `127.0.0.1:<port assigned by the system><callbackPath>`.
//!
//! Differences:
//! - The server is `zc_net::server::Server` on its own thread; `close()` cancels it and joins
//!   the thread. `waitForCallback()` is a blocking wait with a timeout and a cancel token
//!   (`Ok(None)` when the timeout passed); the original's promise never times out by itself.
//! - The error is [`LocalhostCallbackError`] (the original's `Error` with `code`,
//!   `oauthError`, `oauthErrorDescription` as variant fields).
//! - The callback `url` is `http://127.0.0.1` followed by the request target as sent; the
//!   original's `new URL(...).toString()` re-serializes it (equal for the probed targets;
//!   targets with characters WHATWG URL would escape are read, not probed).
//! - [`create_mcp_oauth_callback_server`] adapts it to the seam of `mcp/oauth_interactive.rs`;
//!   there the denial is an `McpOAuthError::Other` with the same message (that enum has no
//!   code-carrying variant for it).
//!
//! Probe: lanes/t22/auth_probe.ts (callback rows: 10 of 10 equal in the tests below).

use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use zc_net::server::{IncomingRequest, ResponseWriter, Server};
use zc_rt::CancelToken;

use crate::mcp::oauth_errors::McpOAuthError;
use crate::mcp::oauth_interactive::{
    CreateMcpOAuthCallbackServer, McpOAuthCallback, McpOAuthCallbackServer,
};

const LOCALHOST: &str = "127.0.0.1";
pub const SUCCESS_TEXT: &str =
    "Authorization successful! You may close this window and return to the CLI.";
pub const FAILURE_TEXT: &str =
    "Authorization failed. You may close this window and return to the CLI.";

/// The stable code of a denial (`error` of RFC 6749 section 4.1.2.1).
pub const MCP_OAUTH_CALLBACK_DENIED_ERROR_CODE: &str = "MCP_OAUTH_CALLBACK_DENIED";

/// The failures of the listener.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocalhostCallbackError {
    /// `McpOAuthCallbackDeniedError`.
    Denied {
        oauth_error: String,
        oauth_error_description: Option<String>,
    },
    MissingCode,
    Other(String),
}

impl LocalhostCallbackError {
    pub fn message(&self) -> String {
        match self {
            Self::Denied { oauth_error, .. } => format!(
                "OAuth authorization was rejected by the authorization server: {oauth_error}"
            ),
            Self::MissingCode => "OAuth callback is missing an authorization code.".into(),
            Self::Other(message) => message.clone(),
        }
    }

    pub fn code(&self) -> Option<&'static str> {
        matches!(self, Self::Denied { .. }).then_some(MCP_OAUTH_CALLBACK_DENIED_ERROR_CODE)
    }
}

/// `LocalhostOAuthCallback`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalhostOAuthCallback {
    pub code: String,
    pub url: String,
}

type Outcome = Result<LocalhostOAuthCallback, LocalhostCallbackError>;

struct Slot {
    outcome: Mutex<Option<Outcome>>,
    ready: Condvar,
}

impl Slot {
    fn settle(&self, outcome: Outcome) {
        let mut guard = self.outcome.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_none() {
            *guard = Some(outcome);
            self.ready.notify_all();
        }
    }
}

/// `LocalhostOAuthCallbackServer`.
pub struct LocalhostOAuthCallbackServer {
    pub callback_path: String,
    pub callback_url: String,
    slot: Arc<Slot>,
    cancel: CancelToken,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
}

/// `createLocalhostOAuthCallbackServer({ callbackPath, state })`.
pub fn create_localhost_oauth_callback_server(
    callback_path: &str,
    state: &str,
) -> Result<LocalhostOAuthCallbackServer, LocalhostCallbackError> {
    let server =
        Server::bind((LOCALHOST, 0)).map_err(|e| LocalhostCallbackError::Other(e.to_string()))?;
    let port = server.local_addr().port();
    let slot = Arc::new(Slot {
        outcome: Mutex::new(None),
        ready: Condvar::new(),
    });
    let cancel = CancelToken::new();
    let handler_slot = slot.clone();
    let path = callback_path.to_string();
    let expected_state = state.to_string();
    let handler = move |request: &mut IncomingRequest<'_>, response: &mut ResponseWriter<'_>| {
        let (status, settle) = answer(request, &path, &expected_state);
        if let Some(outcome) = settle {
            handler_slot.settle(outcome);
        }
        let text = if status == 200 {
            SUCCESS_TEXT
        } else {
            FAILURE_TEXT
        };
        response.status(status);
        response.send_text(text)
    };
    let serve_cancel = cancel.clone();
    let thread = std::thread::Builder::new()
        .name("oauth-callback".into())
        .spawn(move || {
            let _ = server.serve(handler, &serve_cancel);
        })
        .map_err(|e| LocalhostCallbackError::Other(e.to_string()))?;
    Ok(LocalhostOAuthCallbackServer {
        callback_path: callback_path.to_string(),
        callback_url: format!("http://{LOCALHOST}:{port}{callback_path}"),
        slot,
        cancel,
        thread: Mutex::new(Some(thread)),
    })
}

fn answer(request: &IncomingRequest<'_>, path: &str, state: &str) -> (u16, Option<Outcome>) {
    if request.path() != path {
        return (404, None);
    }
    let pairs = request.query_pairs();
    let get = |name: &str| {
        pairs
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.clone())
    };
    // A foreign state (a concurrent transaction, a stale URL, a prefetch) answers 400 and the
    // wait goes on.
    if get("state").unwrap_or_default() != state {
        return (400, None);
    }
    if let Some(oauth_error) = get("error").filter(|e| !e.is_empty()) {
        return (
            400,
            Some(Err(LocalhostCallbackError::Denied {
                oauth_error,
                oauth_error_description: get("error_description").filter(|d| !d.is_empty()),
            })),
        );
    }
    let code = get("authCode").or_else(|| get("code")).unwrap_or_default();
    if code.is_empty() {
        return (400, Some(Err(LocalhostCallbackError::MissingCode)));
    }
    let url = format!("http://{LOCALHOST}{}", request.target);
    (200, Some(Ok(LocalhostOAuthCallback { code, url })))
}

impl LocalhostOAuthCallbackServer {
    /// Waits for the outcome; `Ok(None)` after `timeout`.
    pub fn wait_for_callback(
        &self,
        timeout: Duration,
        cancel: &CancelToken,
    ) -> Result<Option<LocalhostOAuthCallback>, LocalhostCallbackError> {
        let deadline = Instant::now() + timeout;
        let mut guard = self.slot.outcome.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if let Some(outcome) = guard.as_ref() {
                return outcome.clone().map(Some);
            }
            if let Some(reason) = cancel.reason() {
                return Err(LocalhostCallbackError::Other(format!("{reason:?}")));
            }
            let now = Instant::now();
            if now >= deadline {
                return Ok(None);
            }
            let step = (deadline - now).min(Duration::from_millis(100));
            guard = self
                .slot
                .ready
                .wait_timeout(guard, step)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }

    /// Stops the listener (idempotent).
    pub fn close(&self) {
        self.cancel.cancel(zc_rt::CancelReason::Shutdown);
        let handle = self.thread.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(handle) = handle {
            let _ = handle.join();
        }
    }
}

impl Drop for LocalhostOAuthCallbackServer {
    fn drop(&mut self) {
        self.close();
    }
}

impl McpOAuthCallbackServer for LocalhostOAuthCallbackServer {
    fn callback_url(&self) -> String {
        self.callback_url.clone()
    }

    fn wait_for_callback(
        &self,
        timeout: Duration,
        cancel: &CancelToken,
    ) -> Result<Option<McpOAuthCallback>, McpOAuthError> {
        if let Some(reason) = cancel.reason() {
            return Err(McpOAuthError::Cancelled(reason));
        }
        match LocalhostOAuthCallbackServer::wait_for_callback(self, timeout, cancel) {
            Ok(found) => Ok(found.map(|cb| McpOAuthCallback {
                url: cb.url,
                code: cb.code,
            })),
            Err(_) if cancel.reason().is_some() => Err(McpOAuthError::Cancelled(
                cancel.reason().unwrap_or(zc_rt::CancelReason::User),
            )),
            Err(error) => Err(McpOAuthError::other(error.message())),
        }
    }

    fn close(&self) {
        LocalhostOAuthCallbackServer::close(self);
    }
}

/// The default callback server factory of the MCP OAuth seam.
pub fn create_mcp_oauth_callback_server() -> CreateMcpOAuthCallbackServer {
    Arc::new(|path: &str, state: &str| {
        let server = create_localhost_oauth_callback_server(path, state)
            .map_err(|e| McpOAuthError::other(e.message()))?;
        Ok(Arc::new(server) as Arc<dyn McpOAuthCallbackServer>)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use zc_net::client::{Client, ClientOptions, Request};
    use zc_net::url::Url;

    fn hit(client: &Client, url: &str) -> (u16, String, String) {
        let response = client
            .send(Request::get(Url::parse(url).unwrap()), &CancelToken::new())
            .unwrap();
        let status = response.status;
        let ct = response
            .headers
            .get("content-type")
            .unwrap_or("")
            .to_string();
        (status, ct, response.text(1 << 20).unwrap())
    }

    #[test]
    fn rows_of_the_probe() {
        let client = Client::new(ClientOptions::default());
        let ct = "text/plain; charset=utf-8".to_string();
        let ok = |t: &str| (200u16, ct.clone(), t.to_string());
        let cb = create_localhost_oauth_callback_server("/cb", "st").unwrap();
        let port = cb
            .callback_url
            .rsplit(':')
            .next()
            .unwrap()
            .trim_end_matches("/cb")
            .to_string();
        assert_eq!(
            cb.callback_url.replace(&format!(":{port}/"), ":PORT/"),
            "http://127.0.0.1:PORT/cb"
        );
        let at = |q: &str| cb.callback_url.replace("/cb", q);
        assert_eq!(
            hit(&client, &at("/other?state=st&code=c")),
            (404, ct.clone(), FAILURE_TEXT.into())
        );
        assert_eq!(
            hit(&client, &at("/cb?state=zz&code=c")),
            (400, ct.clone(), FAILURE_TEXT.into())
        );
        assert_eq!(
            hit(&client, &at("/cb?state=st&code=c1&x=%20y")),
            ok(SUCCESS_TEXT)
        );
        assert_eq!(hit(&client, &at("/cb?state=st&code=c2")), ok(SUCCESS_TEXT));
        let got = cb
            .wait_for_callback(Duration::from_secs(1), &CancelToken::new())
            .unwrap()
            .unwrap();
        assert_eq!(
            got,
            LocalhostOAuthCallback {
                code: "c1".into(),
                url: "http://127.0.0.1/cb?state=st&code=c1&x=%20y".into()
            }
        );
        cb.close();

        let cb2 = create_localhost_oauth_callback_server("/cb", "st").unwrap();
        let r2 = hit(
            &client,
            &format!(
                "{}?state=st&error=access_denied&error_description=no",
                cb2.callback_url
            ),
        );
        assert_eq!((r2.0, r2.2.as_str()), (400, FAILURE_TEXT));
        let denied = cb2
            .wait_for_callback(Duration::from_secs(1), &CancelToken::new())
            .unwrap_err();
        assert_eq!(
            (denied.message(), denied.code()),
            (
                "OAuth authorization was rejected by the authorization server: access_denied"
                    .to_string(),
                Some("MCP_OAUTH_CALLBACK_DENIED")
            )
        );
        assert_eq!(
            denied,
            LocalhostCallbackError::Denied {
                oauth_error: "access_denied".into(),
                oauth_error_description: Some("no".into())
            }
        );

        let cb3 = create_localhost_oauth_callback_server("/cb", "st").unwrap();
        let r3 = hit(
            &client,
            &format!("{}?state=st&authCode=ac&code=cc", cb3.callback_url),
        );
        let got3 = cb3
            .wait_for_callback(Duration::from_secs(1), &CancelToken::new())
            .unwrap()
            .unwrap();
        assert_eq!((r3.0, got3.code.as_str()), (200, "ac"));

        let cb4 = create_localhost_oauth_callback_server("/cb", "st").unwrap();
        let r4 = hit(&client, &format!("{}?state=st", cb4.callback_url));
        let e4 = cb4
            .wait_for_callback(Duration::from_secs(1), &CancelToken::new())
            .unwrap_err();
        assert_eq!(
            (r4.0, e4.message().as_str()),
            (400, "OAuth callback is missing an authorization code.")
        );

        let cb5 = create_localhost_oauth_callback_server("/cb", "st").unwrap();
        assert_eq!(
            cb5.wait_for_callback(Duration::from_millis(30), &CancelToken::new())
                .unwrap(),
            None
        );
    }
}
