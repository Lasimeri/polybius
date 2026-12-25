//! Port of `packages/services/src/zcode-agent/zcodeAgentPresentationSurface.ts` (24 lines): whether
//! an agent is told that a desktop program shows what it writes.
//!
//! That follows from facts the host already has, never from a switch that each caller would have to
//! hand on. A plain HTTP server or an app server started by hand has neither fact and stays a
//! terminal, so that the desktop's prompt reaches nobody else.
//!
//! Proven by the 36 `surface` rows of lanes/t26/group_e_probe.out, every combination of the three
//! facts, the 4 cases of the original's own test among them (node 26.15.0; 24.14.0, which the
//! original pins, is not measured).

use zc_shared::service_authority::ServiceAuthorityMode;

/// What shows an agent's output, where it is no terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZCodeAgentPresentationSurface {
    /// `"desktop"`
    Desktop,
}

impl ZCodeAgentPresentationSurface {
    /// The name in the original's words.
    pub fn as_str(self) -> &'static str {
        match self {
            ZCodeAgentPresentationSurface::Desktop => "desktop",
        }
    }
}

/// The kind of host that runs an agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZCodeAgentRuntimeSurface {
    /// `"desktop_local_host"`
    DesktopLocalHost,
    /// `"remote_workspace_host"`
    RemoteWorkspaceHost,
}

/// What a host knows about itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ZCodeAgentPresentationHostFacts {
    /// The kind of host.
    pub runtime_surface: Option<ZCodeAgentRuntimeSurface>,
    /// Who the services answer to.
    pub service_authority_mode: Option<ServiceAuthorityMode>,
    /// Whether the desktop's prompt is switched on for this user; absent means yes.
    pub desktop_context_prompt_enabled: Option<bool>,
}

/// The surface that follows from `facts`; `None` for a terminal.
pub fn resolve_zcode_agent_presentation_surface(
    facts: ZCodeAgentPresentationHostFacts,
) -> Option<ZCodeAgentPresentationSurface> {
    let is_desktop_host = facts.runtime_surface == Some(ZCodeAgentRuntimeSurface::DesktopLocalHost)
        || facts.service_authority_mode == Some(ServiceAuthorityMode::DesktopAttachedRemote);
    (is_desktop_host && facts.desktop_context_prompt_enabled != Some(false))
        .then_some(ZCodeAgentPresentationSurface::Desktop)
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    #[test]
    fn the_surface_is_that_of_the_rows() {
        let rows: Vec<Value> = include_str!("../../../../lanes/t26/group_e_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row"))
            .filter(|row| row["kind"] == "surface")
            .collect();
        assert_eq!(rows.len(), 36);
        for row in &rows {
            let facts = &row["facts"];
            let runtime_surface = facts["runtimeSurface"].as_str().map(|name| match name {
                "desktop_local_host" => ZCodeAgentRuntimeSurface::DesktopLocalHost,
                "remote_workspace_host" => ZCodeAgentRuntimeSurface::RemoteWorkspaceHost,
                other => panic!("no host {other}"),
            });
            let service_authority_mode = facts["serviceAuthorityMode"]
                .as_str()
                .map(|name| ServiceAuthorityMode::parse(name).expect("a mode"));
            let answer =
                resolve_zcode_agent_presentation_surface(ZCodeAgentPresentationHostFacts {
                    runtime_surface,
                    service_authority_mode,
                    desktop_context_prompt_enabled: facts["desktopContextPromptEnabled"].as_bool(),
                });
            assert_eq!(
                row["answer"].as_str(),
                answer.map(ZCodeAgentPresentationSurface::as_str),
                "{row}"
            );
        }
    }
}
