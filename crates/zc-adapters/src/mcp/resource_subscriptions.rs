//! Port of `apps/zcode-cli/packages/adapters/src/mcp/resource-subscriptions.ts` (77 lines).
//!
//! The registry of MCP resource subscriptions (memory only, no IO). Key = (serverName, uri) to
//! a set of subscriber keys; a connection shared by several sessions subscribes at the server
//! once, so `add` tells the caller "subscribe at the server" only on 0 to 1, and `remove` tells
//! it "unsubscribe at the server" only on 1 to 0. The real server requests, the replay after a
//! reconnect and the logging live in the adapter; this only counts and takes snapshots.
//!
//! JavaScript `Map` and `Set` keep insertion order; here every level is a vector of entries in
//! insertion order, so every listing comes out in the original's order.

use serde::Serialize;

/// The answer of [`McpResourceSubscriptionRegistry::add`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct McpSubscriptionAdded {
    pub first: bool,
}

/// The answer of [`McpResourceSubscriptionRegistry::remove`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct McpSubscriptionRemoved {
    pub last: bool,
}

/// One (server, uri) released by [`McpResourceSubscriptionRegistry::remove_by_prefix`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpReleasedSubscription {
    pub server_name: String,
    pub uri: String,
}

type Subscribers = Vec<String>;
type ByUri = Vec<(String, Subscribers)>;

/// The subscription registry.
#[derive(Debug, Clone, Default)]
pub struct McpResourceSubscriptionRegistry {
    by_server: Vec<(String, ByUri)>,
}

impl McpResourceSubscriptionRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    fn server(&self, server_name: &str) -> Option<&ByUri> {
        self.by_server
            .iter()
            .find(|(name, _)| name == server_name)
            .map(|(_, by_uri)| by_uri)
    }

    /// Registers a subscriber; answers whether it is the first of that (server, uri).
    pub fn add(
        &mut self,
        server_name: &str,
        uri: &str,
        subscriber_key: &str,
    ) -> McpSubscriptionAdded {
        let index = match self.by_server.iter().position(|(n, _)| n == server_name) {
            Some(index) => index,
            None => {
                self.by_server.push((server_name.to_string(), Vec::new()));
                self.by_server.len() - 1
            }
        };
        let by_uri = &mut self.by_server[index].1;
        let index = match by_uri.iter().position(|(u, _)| u == uri) {
            Some(index) => index,
            None => {
                by_uri.push((uri.to_string(), Vec::new()));
                by_uri.len() - 1
            }
        };
        let subscribers = &mut by_uri[index].1;
        let first = subscribers.is_empty();
        if !subscribers.iter().any(|key| key == subscriber_key) {
            subscribers.push(subscriber_key.to_string());
        }
        McpSubscriptionAdded { first }
    }

    /// Withdraws a subscriber; `None` when it was not registered, otherwise whether it was the
    /// last (then the uri is gone from the registry).
    pub fn remove(
        &mut self,
        server_name: &str,
        uri: &str,
        subscriber_key: &str,
    ) -> Option<McpSubscriptionRemoved> {
        let by_uri = &mut self.by_server.iter_mut().find(|(n, _)| n == server_name)?.1;
        let index = by_uri.iter().position(|(u, _)| u == uri)?;
        let subscribers = &mut by_uri[index].1;
        let position = subscribers.iter().position(|key| key == subscriber_key)?;
        subscribers.remove(position);
        if !subscribers.is_empty() {
            return Some(McpSubscriptionRemoved { last: false });
        }
        by_uri.remove(index);
        Some(McpSubscriptionRemoved { last: true })
    }

    /// Clears by subscriber key prefix (a session closes); answers the (server, uri) that
    /// dropped to zero and must be unsubscribed at the server.
    pub fn remove_by_prefix(
        &mut self,
        subscriber_key_prefix: &str,
    ) -> Vec<McpReleasedSubscription> {
        let mut released = Vec::new();
        for (server_name, by_uri) in &mut self.by_server {
            by_uri.retain_mut(|(uri, subscribers)| {
                subscribers.retain(|key| !key.starts_with(subscriber_key_prefix));
                if subscribers.is_empty() {
                    released.push(McpReleasedSubscription {
                        server_name: server_name.clone(),
                        uri: uri.clone(),
                    });
                    return false;
                }
                true
            });
        }
        released
    }

    /// The subscribers of a uri (attached to `resources/updated`).
    pub fn subscribers(&self, server_name: &str, uri: &str) -> Vec<String> {
        self.server(server_name)
            .and_then(|by_uri| by_uri.iter().find(|(u, _)| u == uri))
            .map(|(_, subscribers)| subscribers.clone())
            .unwrap_or_default()
    }

    /// Every subscriber of a server, deduplicated (attached to `resources/list_changed`).
    pub fn all_subscribers(&self, server_name: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for (_, keys) in self.server(server_name).into_iter().flatten() {
            for key in keys {
                if !out.contains(key) {
                    out.push(key.clone());
                }
            }
        }
        out
    }

    /// The uris registered for a server (replayed after a reconnect).
    pub fn uris(&self, server_name: &str) -> Vec<String> {
        self.server(server_name)
            .map(|by_uri| by_uri.iter().map(|(uri, _)| uri.clone()).collect())
            .unwrap_or_default()
    }

    /// Snapshot (tests, diagnostics): serverName to uri to subscriber count.
    pub fn counts(&self) -> serde_json::Map<String, serde_json::Value> {
        let mut out = serde_json::Map::new();
        for (server_name, by_uri) in &self.by_server {
            let inner: serde_json::Map<String, serde_json::Value> = by_uri
                .iter()
                .map(|(uri, subscribers)| (uri.clone(), subscribers.len().into()))
                .collect();
            out.insert(server_name.clone(), inner.into());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROBE: &str = include_str!("../../../../lanes/t22/leaves_probe.out");

    fn expect(op: &str) -> &'static str {
        let prefix = format!("subs\t{op}\t");
        let line = PROBE
            .lines()
            .find(|line| line.starts_with(&prefix))
            .expect("every step has a probe row");
        &line[prefix.len()..]
    }

    fn json<T: Serialize>(value: &T) -> String {
        serde_json::to_string(value).expect("plain data serializes")
    }

    #[test]
    fn registry_matches_probe() {
        let mut r = McpResourceSubscriptionRegistry::new();
        let rows: Vec<(&str, String)> = vec![
            ("add s1 u1 a", json(&r.add("s1", "u1", "sess-a:1"))),
            ("add s1 u1 b", json(&r.add("s1", "u1", "sess-b:1"))),
            ("add s1 u1 a again", json(&r.add("s1", "u1", "sess-a:1"))),
            ("add s1 u2 a", json(&r.add("s1", "u2", "sess-a:2"))),
            ("add s2 u1 b", json(&r.add("s2", "u1", "sess-b:2"))),
            ("counts", json(&r.counts())),
            ("subscribers s1 u1", json(&r.subscribers("s1", "u1"))),
            ("all s1", json(&r.all_subscribers("s1"))),
            ("uris s1", json(&r.uris("s1"))),
            ("remove unknown", json(&r.remove("s1", "u9", "x"))),
            ("remove s1 u1 b", json(&r.remove("s1", "u1", "sess-b:1"))),
            (
                "remove s1 u1 b again",
                json(&r.remove("s1", "u1", "sess-b:1")),
            ),
            ("removeByPrefix sess-a", json(&r.remove_by_prefix("sess-a"))),
            ("counts after", json(&r.counts())),
            ("remove s2 u1 b", json(&r.remove("s2", "u1", "sess-b:2"))),
            ("counts end", json(&r.counts())),
            ("uris none", json(&r.uris("zz"))),
        ];
        for (op, got) in &rows {
            assert_eq!(got, expect(op), "{op}");
        }
        assert_eq!(rows.len(), 17);
    }
}
