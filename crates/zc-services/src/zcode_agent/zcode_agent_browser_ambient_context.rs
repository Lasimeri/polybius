//! Port of `packages/services/src/zcode-agent/zcodeAgentBrowserAmbientContext.ts` (134 lines): what
//! a prompt may say of the browser beside it, the number of open tabs and the current address.
//!
//! The collection only reads. A failure of the browser is no answer (`None`) and never stops the
//! prompt. A page that was finalized is a user's tab, one whose handoff was not finalized is still
//! a controlled one: both count, or the next turn would take an empty list for a lost browser.
//!
//! Differences:
//! - The collection and both calls of the executor take a cancel token, which the original does not
//!   have. Its firing is the only error.
//! - The two questions to the browser run side by side on threads of `zc_rt::par`, so their order
//!   is not fixed; the original asks for the controlled tabs first.
//!
//! No Debug: [`BrowserAmbientContextTarget`] and the two inputs, which hold a user's paths and a
//! command that can carry an address. No address is put into an error or a log line.
//!
//! Proven by the 43 `collect` rows of lanes/t26/browser_ambient_context_probe.out (node 26.15.0;
//! 24.14.0, which the original pins, is not measured).

use serde::Serialize;
use serde_json::Value;
use zc_rt::CancelToken;
use zc_rt::error::RtResult;
use zc_shared::browser_use::backend::BrowserBackendDescriptor;
use zc_shared::browser_use::commands::{BrowserClientMode, BrowserCommand};
use zc_shared::zcode_protocol::index::ZCodeBrowserAmbientContext;

/// Whether a browser's session must stand or may come from the memory of an earlier one.
#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum BrowserAmbientSessionContext {
    /// `"live"`
    Live,
    /// `"cached"`
    Cached,
}

/// Who asks which browsers there are.
#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserAmbientListInput {
    /// The request.
    pub request_id: String,
    /// The session.
    pub session_id: String,
    /// The turn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    /// What tells one workspace from another.
    pub workspace_key: String,
    /// The workspace's path.
    pub workspace_path: String,
    /// The workspace's identity.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The remote session.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote_session_id: Option<String>,
    /// The client's mode.
    pub client_mode: BrowserClientMode,
    /// Which session is meant.
    pub session_context: BrowserAmbientSessionContext,
}

/// One command to one browser.
#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserAmbientExecuteInput {
    /// The browser.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub browser_id: Option<String>,
    /// The generation of its connection.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub browser_generation: Option<u64>,
    /// Who asks, with a request id of its own.
    #[serde(flatten)]
    pub scope: BrowserAmbientListInput,
    /// The command.
    pub command: BrowserCommand,
}

/// The way to the browsers.
pub trait BrowserAmbientContextExecutor: Send + Sync {
    /// The browsers that can be reached.
    fn list(
        &self,
        input: BrowserAmbientListInput,
        cancel: &CancelToken,
    ) -> RtResult<Vec<BrowserBackendDescriptor>>;

    /// Runs a command; its answer is checked by the caller.
    fn execute(&self, input: BrowserAmbientExecuteInput, cancel: &CancelToken) -> RtResult<Value>;
}

/// The session whose browser is asked.
pub struct BrowserAmbientContextTarget {
    /// The session.
    pub session_id: String,
    /// The workspace's path.
    pub workspace_path: String,
    /// The workspace's identity.
    pub workspace_identity: Option<String>,
    /// The remote session.
    pub remote_session_id: Option<String>,
    /// The client's mode; without one it is the desktop's.
    pub client_mode: Option<BrowserClientMode>,
}

/// The number of open tabs and the current address, or `None` when there is nothing to say.
pub fn collect_browser_ambient_context(
    executor: Option<&dyn BrowserAmbientContextExecutor>,
    target: &BrowserAmbientContextTarget,
    cancel: &CancelToken,
) -> RtResult<Option<ZCodeBrowserAmbientContext>> {
    use zc_shared::browser_use::backend::BrowserBackendType;

    let Some(executor) = executor else {
        return Ok(None);
    };
    cancel.check()?;
    let listed = executor.list(scope(target), cancel);
    cancel.check()?;
    let browsers = listed.unwrap_or_default();
    let Some(browser) = browsers
        .iter()
        .find(|browser| browser.type_ == BrowserBackendType::Iab)
    else {
        return Ok(None);
    };
    let commands = vec![BrowserCommand::List, BrowserCommand::ListUserTabs];
    let answers = zc_rt::par::par_map(commands, 2, |command| {
        let input = BrowserAmbientExecuteInput {
            browser_id: Some(browser.id.clone()),
            browser_generation: Some(browser.generation),
            scope: scope(target),
            command,
        };
        executor.execute(input, cancel).ok()
    });
    cancel.check()?;
    let mut answers = answers.into_iter();
    let controlled = tabs(answers.next().flatten(), "tabs", "tabId");
    let users = tabs(answers.next().flatten(), "userTabs", "id");
    let ids: std::collections::HashSet<&str> = controlled
        .iter()
        .chain(&users)
        .map(|tab| tab.id.as_str())
        .collect();
    if ids.is_empty() {
        return Ok(None);
    }
    let current = controlled
        .iter()
        .find(|tab| tab.active)
        .and_then(|tab| tab.url.as_deref())
        .or_else(|| users.first()?.url.as_deref())
        .or_else(|| controlled.last()?.url.as_deref());
    Ok(Some(ZCodeBrowserAmbientContext {
        tab_count: ids.len() as u64,
        current_url: current.and_then(sanitize_ambient_url),
    }))
}

/// Who asks, with a new request id.
fn scope(target: &BrowserAmbientContextTarget) -> BrowserAmbientListInput {
    let given = |text: &Option<String>| text.clone().filter(|text| !text.is_empty());
    let workspace_key = target
        .workspace_identity
        .as_deref()
        .map(|identity| identity.trim_matches(zc_json::number::is_js_whitespace))
        .filter(|identity| !identity.is_empty())
        .unwrap_or(&target.workspace_path);
    BrowserAmbientListInput {
        request_id: zc_libs::ids::uuid_v4(),
        session_id: target.session_id.clone(),
        turn_id: None,
        workspace_key: workspace_key.to_owned(),
        workspace_path: target.workspace_path.clone(),
        workspace_identity: given(&target.workspace_identity),
        remote_session_id: given(&target.remote_session_id),
        client_mode: target
            .client_mode
            .unwrap_or(BrowserClientMode::DesktopContinuous),
        session_context: BrowserAmbientSessionContext::Live,
    }
}

struct Tab {
    id: String,
    url: Option<String>,
    active: bool,
}

/// The tabs of one answer; none when the browser failed or its answer is not of the protocol.
fn tabs(answer: Option<Value>, list: &str, id: &str) -> Vec<Tab> {
    let parsed = answer.and_then(|answer| {
        zc_shared::browser_use::result::browser_command_result_schema()
            .parse(&answer)
            .ok()
    });
    let Some(result) = parsed.filter(|result| result["ok"] == true) else {
        return Vec::new();
    };
    let text = |value: &Value| value.as_str().map(str::to_owned);
    result[list]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|tab| {
            Some(Tab {
                id: text(&tab[id])?,
                url: text(&tab["url"]),
                active: tab["active"] == true,
            })
        })
        .collect()
}

/// The address without a user name and a password; none for another scheme than a page's and for an
/// address that is too long for the protocol.
fn sanitize_ambient_url(raw: &str) -> Option<String> {
    let mut url = zc_net::url::Url::parse(raw).ok()?;
    if !matches!(url.scheme(), "about" | "http" | "https") {
        return None;
    }
    url.set_credentials("", "");
    Some(url.href()).filter(|href| href.encode_utf16().count() <= 4096)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::sync::{Condvar, Mutex};
    use std::time::Duration;

    use serde_json::json;
    use zc_rt::CancelReason;
    use zc_rt::error::RtError;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/browser_ambient_context_probe.out");
    const LIMIT: Duration = Duration::from_secs(10);

    /// Writes out the long addresses that the record holds as a head and a number of repeats.
    fn whole(value: &Value) -> Value {
        match value {
            Value::Object(members) if members.contains_key("repeats") => {
                let repeats = members["repeats"].as_u64().expect("a number") as usize;
                let head = members["head"].as_str().expect("a head");
                Value::String(format!("{head}{}", "a".repeat(repeats)))
            }
            Value::Object(members) => members
                .iter()
                .map(|(name, inner)| (name.clone(), whole(inner)))
                .collect(),
            Value::Array(items) => items.iter().map(whole).collect(),
            other => other.clone(),
        }
    }

    /// The executor of one row; it records what it is asked.
    struct Double {
        row: Value,
        calls: Mutex<Vec<Value>>,
        ids: Mutex<Vec<String>>,
    }

    impl Double {
        fn new(row: Value) -> Self {
            Double {
                row,
                calls: Mutex::default(),
                ids: Mutex::default(),
            }
        }

        fn take(&self, what: &str, input: impl Serialize) {
            let mut call = serde_json::to_value(input).expect("the input is JSON");
            let id = call["requestId"].as_str().expect("an id").to_owned();
            let is_uuid = id.len() == 36 && id.as_bytes()[14] == b'4';
            call["requestId"] = json!(if is_uuid { "UUID" } else { "other" });
            call["what"] = json!(what);
            self.ids.lock().expect("no test panics here").push(id);
            self.calls.lock().expect("no test panics here").push(call);
        }

        fn answer(&self, member: &str) -> RtResult<Value> {
            match &self.row[member] {
                Value::String(text) if text == "fails" => Err(RtError::Closed),
                value => Ok(value.clone()),
            }
        }
    }

    impl BrowserAmbientContextExecutor for Double {
        fn list(
            &self,
            input: BrowserAmbientListInput,
            _cancel: &CancelToken,
        ) -> RtResult<Vec<BrowserBackendDescriptor>> {
            self.take("list", input);
            let list = self.answer("list")?;
            Ok(serde_json::from_value(list).expect("descriptors"))
        }

        fn execute(
            &self,
            input: BrowserAmbientExecuteInput,
            _cancel: &CancelToken,
        ) -> RtResult<Value> {
            let member = match input.command {
                BrowserCommand::List => "controlled",
                _ => "users",
            };
            self.take("execute", input);
            self.answer(member)
        }
    }

    fn target(value: &Value) -> BrowserAmbientContextTarget {
        let text = |name: &str| value[name].as_str().map(str::to_owned);
        BrowserAmbientContextTarget {
            session_id: text("sessionId").expect("a session"),
            workspace_path: text("workspacePath").expect("a path"),
            workspace_identity: text("workspaceIdentity"),
            remote_session_id: text("remoteSessionId"),
            client_mode: value
                .get("clientMode")
                .map(|mode| serde_json::from_value(mode.clone()).expect("a mode")),
        }
    }

    fn rows() -> Vec<Value> {
        RECORD
            .lines()
            .map(|line| whole(&serde_json::from_str(line).expect("a row is JSON")))
            .filter(|row| row["kind"] == "collect")
            .collect()
    }

    #[test]
    fn the_context_of_the_original() {
        let rows = rows();
        assert_eq!(rows.len(), 43);
        let mut failures = Vec::new();
        for row in rows {
            let name = row["name"].to_string();
            let double = Double::new(row);
            let row = &double.row;
            let executor: Option<&dyn BrowserAmbientContextExecutor> = if row["absent"] == true {
                None
            } else {
                Some(&double)
            };
            let context = collect_browser_ambient_context(
                executor,
                &target(&row["target"]),
                &CancelToken::new(),
            );
            let context = serde_json::to_value(context.ok()).expect("a context is JSON");
            if context != row["context"] {
                failures.push(format!("{name}: another context"));
            }
            let mut calls = double.calls.lock().expect("no test panics here").clone();
            // The two commands are asked side by side.
            calls.sort_by_key(|call| call["command"]["method"] == "listUserTabs");
            if Value::Array(calls) != row["calls"] {
                failures.push(format!("{name}: other calls"));
            }
            let ids = double.ids.lock().expect("no test panics here");
            if json!(ids.iter().collect::<HashSet<_>>().len()) != row["ids"] {
                failures.push(format!("{name}: the ids are not each their own"));
            }
        }
        assert!(failures.is_empty(), "{failures:#?}");
    }

    /// Answers a command only when both have been asked.
    struct Together {
        inner: Double,
        asked: Mutex<usize>,
        changed: Condvar,
    }

    impl BrowserAmbientContextExecutor for Together {
        fn list(
            &self,
            input: BrowserAmbientListInput,
            cancel: &CancelToken,
        ) -> RtResult<Vec<BrowserBackendDescriptor>> {
            self.inner.list(input, cancel)
        }

        fn execute(
            &self,
            input: BrowserAmbientExecuteInput,
            cancel: &CancelToken,
        ) -> RtResult<Value> {
            let mut asked = self.asked.lock().expect("no test panics here");
            *asked += 1;
            self.changed.notify_all();
            let (asked, waited) = self
                .changed
                .wait_timeout_while(asked, LIMIT, |asked| *asked < 2)
                .expect("no test panics here");
            drop(asked);
            if waited.timed_out() {
                return Err(RtError::Closed);
            }
            self.inner.execute(input, cancel)
        }
    }

    fn row(name: &str) -> Value {
        rows()
            .into_iter()
            .find(|row| row["name"] == name)
            .expect("the row stands in the record")
    }

    #[test]
    fn both_questions_are_asked_before_one_is_answered() {
        let row = row("a-tab-in-both-lists");
        let about = target(&row["target"]);
        let executor = Together {
            inner: Double::new(row),
            asked: Mutex::default(),
            changed: Condvar::new(),
        };
        let context = collect_browser_ambient_context(Some(&executor), &about, &CancelToken::new());
        assert_eq!(context.ok().flatten().map(|it| it.tab_count), Some(2));
    }

    /// Fires the token inside a call.
    struct Firing {
        inner: Double,
        in_list: bool,
    }

    impl BrowserAmbientContextExecutor for Firing {
        fn list(
            &self,
            input: BrowserAmbientListInput,
            cancel: &CancelToken,
        ) -> RtResult<Vec<BrowserBackendDescriptor>> {
            if self.in_list {
                cancel.cancel(CancelReason::User);
            }
            self.inner.list(input, cancel)
        }

        fn execute(
            &self,
            input: BrowserAmbientExecuteInput,
            cancel: &CancelToken,
        ) -> RtResult<Value> {
            cancel.cancel(CancelReason::User);
            self.inner.execute(input, cancel)
        }
    }

    #[test]
    fn a_cancellation_is_no_missing_browser() {
        let mut failures = Vec::new();
        for (name, fired, in_list, calls) in [
            ("before", true, false, 0),
            ("in the list", false, true, 1),
            ("in a command", false, false, 3),
        ] {
            let row = row("one-tab");
            let about = target(&row["target"]);
            let executor = Firing {
                inner: Double::new(row),
                in_list,
            };
            let cancel = CancelToken::new();
            if fired {
                cancel.cancel(CancelReason::User);
            }
            let answer = collect_browser_ambient_context(Some(&executor), &about, &cancel);
            if !matches!(answer, Err(RtError::Cancelled(_))) {
                failures.push(format!("{name}: no cancellation"));
            }
            if executor
                .inner
                .calls
                .lock()
                .expect("no test panics here")
                .len()
                != calls
            {
                failures.push(format!("{name}: another number of calls"));
            }
        }
        assert!(failures.is_empty(), "{failures:#?}");
    }
}
