//! Port of `packages/shared/src/remoteResourcePackages.ts`: the resource packages deployed to a
//! remote host.

use serde::{Deserialize, Serialize};

/// Every known resource package, in deployment order.
pub const REMOTE_RESOURCE_PACKAGE_IDS: [RemoteResourcePackageId; 7] = [
    RemoteResourcePackageId::ServerBundle,
    RemoteResourcePackageId::NodeRuntime,
    RemoteResourcePackageId::NodePty,
    RemoteResourcePackageId::Glm,
    RemoteResourcePackageId::Bfs,
    RemoteResourcePackageId::Ripgrep,
    RemoteResourcePackageId::Ugrep,
];

/// One of [`REMOTE_RESOURCE_PACKAGE_IDS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RemoteResourcePackageId {
    /// `"server-bundle"`
    ServerBundle,
    /// `"node-runtime"`
    NodeRuntime,
    /// `"node-pty"`
    NodePty,
    /// `"glm"`
    Glm,
    /// `"bfs"`
    Bfs,
    /// `"ripgrep"`
    Ripgrep,
    /// `"ugrep"`
    Ugrep,
}

impl RemoteResourcePackageId {
    /// The id as written on the wire.
    pub fn as_str(self) -> &'static str {
        match self {
            RemoteResourcePackageId::ServerBundle => "server-bundle",
            RemoteResourcePackageId::NodeRuntime => "node-runtime",
            RemoteResourcePackageId::NodePty => "node-pty",
            RemoteResourcePackageId::Glm => "glm",
            RemoteResourcePackageId::Bfs => "bfs",
            RemoteResourcePackageId::Ripgrep => "ripgrep",
            RemoteResourcePackageId::Ugrep => "ugrep",
        }
    }

    /// The package with this id, or `None`.
    pub fn from_id(id: &str) -> Option<Self> {
        REMOTE_RESOURCE_PACKAGE_IDS
            .into_iter()
            .find(|candidate| candidate.as_str() == id)
    }
}

/// The packages that are deployed today.
pub const ACTIVE_REMOTE_RESOURCE_PACKAGE_IDS: [RemoteResourcePackageId; 7] = [
    RemoteResourcePackageId::ServerBundle,
    RemoteResourcePackageId::NodeRuntime,
    RemoteResourcePackageId::NodePty,
    RemoteResourcePackageId::Glm,
    RemoteResourcePackageId::Bfs,
    RemoteResourcePackageId::Ripgrep,
    RemoteResourcePackageId::Ugrep,
];

/// The packages every remote host needs.
pub const REQUIRED_REMOTE_RESOURCE_PACKAGE_IDS: [RemoteResourcePackageId; 2] = [
    RemoteResourcePackageId::ServerBundle,
    RemoteResourcePackageId::NodeRuntime,
];

/// The packages each package depends on; empty today (the TypeScript `{}`).
pub const REMOTE_RESOURCE_PACKAGE_DEPENDENCIES: &[(
    RemoteResourcePackageId,
    &[RemoteResourcePackageId],
)] = &[];

/// The active packages that are not required.
pub fn optional_remote_resource_package_ids() -> Vec<RemoteResourcePackageId> {
    ACTIVE_REMOTE_RESOURCE_PACKAGE_IDS
        .into_iter()
        .filter(|id| !REQUIRED_REMOTE_RESOURCE_PACKAGE_IDS.contains(id))
        .collect()
}

/// A stored package selection (legacy settings).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteResourcePackageSelection {
    /// The selected package ids as stored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_package_ids: Option<Vec<String>>,
}

/// The packages to deploy.
pub fn normalize_remote_resource_package_selection(
    _selection: Option<&RemoteResourcePackageSelection>,
) -> Vec<RemoteResourcePackageId> {
    // This branch keeps a single ZCode agent, so the historical SSH package selection no longer
    // means anything. Whatever an old configuration stored, the new version always deploys the
    // complete active set, so a reconnect never keeps an outdated trimming.
    ACTIVE_REMOTE_RESOURCE_PACKAGE_IDS.to_vec()
}

/// Whether the package is deployed today.
pub fn is_active_remote_resource_package(package_id: RemoteResourcePackageId) -> bool {
    ACTIVE_REMOTE_RESOURCE_PACKAGE_IDS.contains(&package_id)
}

/// Whether `package_id` names a known package.
pub fn is_known_remote_resource_package_id(package_id: &str) -> bool {
    RemoteResourcePackageId::from_id(package_id).is_some()
}

/// Whether every remote host needs the package.
pub fn is_required_remote_resource_package(package_id: RemoteResourcePackageId) -> bool {
    REQUIRED_REMOTE_RESOURCE_PACKAGE_IDS.contains(&package_id)
}

/// The packages `package_id` depends on.
pub fn get_remote_resource_package_dependencies(
    package_id: RemoteResourcePackageId,
) -> &'static [RemoteResourcePackageId] {
    REMOTE_RESOURCE_PACKAGE_DEPENDENCIES
        .iter()
        .find(|(id, _)| *id == package_id)
        .map(|(_, dependencies)| *dependencies)
        .unwrap_or_default()
}

/// Whether `package_id` is selected only because a selected package depends on it.
pub fn is_remote_resource_package_selected_as_dependency(
    package_id: RemoteResourcePackageId,
    selected_package_ids: &[RemoteResourcePackageId],
) -> bool {
    selected_package_ids.iter().any(|&selected_package_id| {
        get_remote_resource_package_dependencies(selected_package_id)
            .iter()
            .any(|&dependency_id| {
                dependency_id == package_id && selected_package_ids.contains(&dependency_id)
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_is_always_the_active_set() {
        let stored = RemoteResourcePackageSelection {
            selected_package_ids: Some(vec!["glm".to_owned()]),
        };
        assert_eq!(
            normalize_remote_resource_package_selection(Some(&stored)),
            ACTIVE_REMOTE_RESOURCE_PACKAGE_IDS.to_vec()
        );
        assert_eq!(
            optional_remote_resource_package_ids(),
            vec![
                RemoteResourcePackageId::NodePty,
                RemoteResourcePackageId::Glm,
                RemoteResourcePackageId::Bfs,
                RemoteResourcePackageId::Ripgrep,
                RemoteResourcePackageId::Ugrep,
            ]
        );
    }

    #[test]
    fn classifies_packages() {
        assert!(is_known_remote_resource_package_id("ugrep"));
        assert!(!is_known_remote_resource_package_id("python"));
        assert!(is_required_remote_resource_package(
            RemoteResourcePackageId::NodeRuntime
        ));
        assert!(!is_required_remote_resource_package(
            RemoteResourcePackageId::Glm
        ));
        assert!(is_active_remote_resource_package(
            RemoteResourcePackageId::Bfs
        ));
        assert!(get_remote_resource_package_dependencies(RemoteResourcePackageId::Glm).is_empty());
        assert!(!is_remote_resource_package_selected_as_dependency(
            RemoteResourcePackageId::Glm,
            &ACTIVE_REMOTE_RESOURCE_PACKAGE_IDS
        ));
        for id in REMOTE_RESOURCE_PACKAGE_IDS {
            assert_eq!(
                serde_json::to_value(id).expect("serializes"),
                serde_json::Value::String(id.as_str().to_owned())
            );
        }
    }
}
