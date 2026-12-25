//! Port of `packages/services/src/runtime-tools/agentProxyEnv.ts` (141 lines): the settings page's
//! HTTP proxy, its list of hosts without a proxy and its own CA certificate, as the variables that
//! an agent's process is started with.
//!
//! An agent is a child process and inherits its host's environment; these pairs go on top of it
//! when it is started, so a changed setting takes effect at the agent's next start.
//! - Proxy: the three standard names in capitals, which win over inherited ones of the same name
//!   (the model registry reads HTTPS_PROXY, then HTTP_PROXY and so on, capitals first), and
//!   ZCODE_HTTP_PROXY, which the shell tool's children read before every other.
//! - No proxy: only the rules of the settings page. ZCODE_NO_PROXY lets the provider's requests use
//!   them without reading the NO_PROXY of the user's shell.
//! - Certificate: only the PEM path of the settings page. NODE_EXTRA_CA_CERTS is read when node
//!   starts; ZCODE_AGENT_CA_CERT gives the adapters and the tools' children the same path.
//!
//! [`build_agent_endpoint_origin_env`] hands the service origin that a host has resolved to its
//! agent, so that both sides judge an official MCP server by the same one; NO CALLER IN THE PORT
//! HANDS IN AN ORIGIN (by search 0 files under crates/ but this one name the function).
//!
//! NO DEBUG: [`AgentRuntimeEnvInput`], for a proxy's address can hold a password.
//!
//! Difference: the original answers an object; here it is a list of pairs in that object's order,
//! empty where the setting is absent or blank.
//!
//! Proven by the 125 `agent-env` and 6 `agent-runtime-env` rows of lanes/t26/group_d_probe.out, 14
//! cases of the original's own test among them (node 26.15.0; 24.14.0, which the original pins, is
//! not measured).

use zc_json::number::is_js_whitespace;
use zc_shared::official_mcp_auth::ZCODE_WORKSPACE_IDENTITY_ENV;
use zc_shared::runtime_env::{
    ZCODE_AGENT_CA_CERT_ENV_KEY, ZCODE_HTTP_PROXY_ENV_KEY, ZCODE_NO_PROXY_ENV_KEY,
};

/// The variables that one setting adds, in their order.
pub type AgentEnv = Vec<(&'static str, String)>;

const PROXY_ENV_KEYS: [&str; 4] = [
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
    ZCODE_HTTP_PROXY_ENV_KEY,
];
const NO_PROXY_ENV_KEYS: [&str; 3] = ["NO_PROXY", "no_proxy", ZCODE_NO_PROXY_ENV_KEY];
const CA_CERT_ENV_KEYS: [&str; 2] = ["NODE_EXTRA_CA_CERTS", ZCODE_AGENT_CA_CERT_ENV_KEY];

/// The settings that [`build_agent_runtime_env`] turns into variables.
#[derive(Clone, Copy, Default)]
pub struct AgentRuntimeEnvInput<'a> {
    /// The proxy's address, with or without a scheme.
    pub http_proxy: Option<&'a str>,
    /// Hosts without a proxy, separated by commas.
    pub no_proxy: Option<&'a str>,
    /// The path of a PEM file.
    pub ca_cert_path: Option<&'a str>,
}

/// The value without white space at its ends; `None` when nothing is left.
fn trimmed(value: Option<&str>) -> Option<&str> {
    value
        .map(|value| value.trim_matches(is_js_whitespace))
        .filter(|value| !value.is_empty())
}

/// The same value under each key; no pair without a value.
fn under_each(keys: &[&'static str], value: Option<&str>) -> AgentEnv {
    value.map_or_else(Vec::new, |value| {
        keys.iter().map(|&key| (key, value.to_owned())).collect()
    })
}

/// Whether an address begins with a scheme and `://`.
fn has_scheme(address: &str) -> bool {
    address.split_once("://").is_some_and(|(scheme, _)| {
        scheme.starts_with(|ch: char| ch.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '.' | '-'))
    })
}

/// The variables of a proxy; an address without a scheme gets `http://`.
pub fn build_agent_proxy_env(http_proxy: Option<&str>) -> AgentEnv {
    let address = trimmed(http_proxy).map(|address| {
        if has_scheme(address) {
            address.to_owned()
        } else {
            format!("http://{address}")
        }
    });
    under_each(&PROXY_ENV_KEYS, address.as_deref())
}

/// The variables of a CA certificate of the user's own.
pub fn build_agent_ca_cert_env(ca_cert_path: Option<&str>) -> AgentEnv {
    under_each(&CA_CERT_ENV_KEYS, trimmed(ca_cert_path))
}

/// The variables of the hosts without a proxy.
pub fn build_agent_no_proxy_env(no_proxy: Option<&str>) -> AgentEnv {
    let hosts: Vec<&str> = no_proxy
        .unwrap_or_default()
        .split(',')
        .filter_map(|host| trimmed(Some(host)))
        .collect();
    under_each(&NO_PROXY_ENV_KEYS, trimmed(Some(&hosts.join(","))))
}

/// All that an agent is started with: proxy, hosts without a proxy, certificate.
pub fn build_agent_runtime_env(input: AgentRuntimeEnvInput) -> AgentEnv {
    let mut env = build_agent_proxy_env(input.http_proxy);
    env.extend(build_agent_no_proxy_env(input.no_proxy));
    env.extend(build_agent_ca_cert_env(input.ca_cert_path));
    env
}

/// The service origin that the host has resolved, for its agent.
pub fn build_agent_endpoint_origin_env(endpoint_origin: Option<&str>) -> AgentEnv {
    under_each(&["ZCODE_BASE_URL"], trimmed(endpoint_origin))
}

/// The identity of a remote workspace, for its agent; a local workspace keeps to its path.
pub fn build_agent_workspace_identity_env(workspace_identity: Option<&str>) -> AgentEnv {
    under_each(&[ZCODE_WORKSPACE_IDENTITY_ENV], trimmed(workspace_identity))
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    fn rows(kind: &str) -> Vec<Value> {
        include_str!("../../../../lanes/t26/group_d_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row"))
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    fn holds(row: &Value, answer: &AgentEnv) -> bool {
        row["answer"] == serde_json::to_value(answer).expect("pairs")
    }

    #[test]
    fn each_setting_gives_the_variables_of_its_rows() {
        let rows = rows("agent-env");
        assert_eq!(rows.len(), 125);
        for (index, row) in rows.iter().enumerate() {
            let build = match row["name"].as_str().expect("a name") {
                "proxy" => build_agent_proxy_env,
                "caCert" => build_agent_ca_cert_env,
                "noProxy" => build_agent_no_proxy_env,
                "endpointOrigin" => build_agent_endpoint_origin_env,
                "workspaceIdentity" => build_agent_workspace_identity_env,
                other => panic!("no function for {other}"),
            };
            assert!(
                holds(row, &build(row["value"].as_str())),
                "row {index}, {}",
                row["name"]
            );
        }
    }

    #[test]
    fn all_settings_together_give_the_variables_of_their_rows() {
        let rows = rows("agent-runtime-env");
        assert_eq!(rows.len(), 6);
        for (index, row) in rows.iter().enumerate() {
            let input = AgentRuntimeEnvInput {
                http_proxy: row["input"]["httpProxy"].as_str(),
                no_proxy: row["input"]["noProxy"].as_str(),
                ca_cert_path: row["input"]["caCertPath"].as_str(),
            };
            assert!(holds(row, &build_agent_runtime_env(input)), "row {index}");
        }
    }
}
