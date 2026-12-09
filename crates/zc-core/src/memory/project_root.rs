//! Port of `apps/zcode-cli/packages/core/src/memory/project-root.ts` (33 lines): the directory
//! of a workspace's project memory under the CLI storage root, keyed by the workspace identity
//! or by the resolved workspace path.
//!
//! Differences from the original:
//! - `createHash("sha256")` is [`sha256_hex`], a FIPS 180-4 SHA-256 written here: zc-core has no
//!   hashing dependency (the same reason as `tool/handlers/tool_perf.rs`, whose copy is private).
//! - `resolve`, `basename` and `join` of `node:path` are the POSIX ones of `runtime::deps`;
//!   `process.platform === "win32"` is `cfg!(windows)`.
//! - `ProjectMemoryRootInput` is public: lane t6's `runtime/helpers/project_memory.rs` builds it.
//!
//! Every expected value in the tests is pinned by `lanes/t8/step6_probe.ts`.

use zc_json::number::is_js_whitespace;

use crate::runtime::deps::{basename, join, resolve_path};

/// `ProjectMemoryRootInput`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectMemoryRootInput {
    /// `cliStorageRoot`
    pub cli_storage_root: String,
    /// `workspaceIdentity?`
    pub workspace_identity: Option<String>,
    /// `workspacePath`
    pub workspace_path: String,
}

/// `resolveProjectMemoryRoot`.
pub fn resolve_project_memory_root(input: &ProjectMemoryRootInput) -> String {
    let workspace_identity = input
        .workspace_identity
        .as_deref()
        .map(|identity| identity.trim_matches(is_js_whitespace))
        .filter(|identity| !identity.is_empty());
    let normalized_workspace_path = resolve_path(&[input.workspace_path.as_str()]);
    let key_source = match workspace_identity {
        Some(identity) => identity.to_string(),
        None => {
            if cfg!(windows) {
                normalized_workspace_path.to_lowercase()
            } else {
                normalized_workspace_path.clone()
            }
        }
    };
    let hash = sha256_hex(key_source.as_bytes())[..16].to_string();
    let slug = if workspace_identity.is_some() {
        "project".to_string()
    } else {
        let name = basename(&normalized_workspace_path);
        sanitize_project_slug(if name.is_empty() { "project" } else { &name })
    };

    join(&[
        input.cli_storage_root.as_str(),
        "memories",
        "projects",
        &format!("{slug}-{hash}"),
        "memory",
    ])
}

fn sanitize_project_slug(value: &str) -> String {
    // `.replace(/[^a-z0-9._-]+/g, "-")`: every run of other characters becomes one dash.
    let mut replaced = String::with_capacity(value.len());
    let mut in_run = false;
    for character in value.to_lowercase().chars() {
        if matches!(character, 'a'..='z' | '0'..='9' | '.' | '_' | '-') {
            replaced.push(character);
            in_run = false;
        } else if !in_run {
            replaced.push('-');
            in_run = true;
        }
    }
    // `.replace(/^-+|-+$/g, "")`, then `.slice(0, 48)` (ASCII only by now).
    let trimmed = replaced.trim_matches('-');
    let slug = &trimmed[..trimmed.len().min(48)];
    if slug.is_empty() {
        "project".to_string()
    } else {
        slug.to_string()
    }
}

/// The SHA-256 round constants (FIPS 180-4, 4.2.2).
const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

/// `createHash("sha256").update(bytes).digest("hex")`.
fn sha256_hex(bytes: &[u8]) -> String {
    let mut state: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_length = (bytes.len() as u64).wrapping_mul(8);
    let mut message = bytes.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_length.to_be_bytes());

    // The padding makes the length a multiple of 64, so no remainder is left.
    for block in message.as_chunks::<64>().0 {
        let mut schedule = [0u32; 64];
        for (word, chunk) in schedule.iter_mut().zip(block.as_chunks::<4>().0) {
            *word = u32::from_be_bytes(*chunk);
        }
        for index in 16..64 {
            let w15 = schedule[index - 15];
            let w2 = schedule[index - 2];
            let s0 = w15.rotate_right(7) ^ w15.rotate_right(18) ^ (w15 >> 3);
            let s1 = w2.rotate_right(17) ^ w2.rotate_right(19) ^ (w2 >> 10);
            schedule[index] = schedule[index - 16]
                .wrapping_add(s0)
                .wrapping_add(schedule[index - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = state;
        for (k, w) in SHA256_K.iter().zip(schedule.iter()) {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let choice = (e & f) ^ (!e & g);
            let t1 = h
                .wrapping_add(s1)
                .wrapping_add(choice)
                .wrapping_add(*k)
                .wrapping_add(*w);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let majority = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(majority);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, value) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *slot = slot.wrapping_add(value);
        }
    }

    state.iter().map(|word| format!("{word:08x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(
        cli_storage_root: &str,
        workspace_identity: Option<&str>,
        workspace_path: &str,
    ) -> String {
        resolve_project_memory_root(&ProjectMemoryRootInput {
            cli_storage_root: cli_storage_root.to_string(),
            workspace_identity: workspace_identity.map(str::to_string),
            workspace_path: workspace_path.to_string(),
        })
    }

    // Each row: what the original's `resolveProjectMemoryRoot` returned (lanes/t8/step6_probe.ts).
    #[test]
    fn memory_roots_equal_the_original() {
        let long = format!("/w/{}", "Abc".repeat(20));
        let unicode = "/w/\u{dc}n\u{ef}code";
        let cases = [
            (
                root("/s", Some("  my-id  "), "/w/a"),
                "/s/memories/projects/project-915430721245ebba/memory",
            ),
            (
                root("/s", Some("   "), "/u/x/My Project!!"),
                "/s/memories/projects/my-project-11c655e4ffa559b3/memory",
            ),
            (
                root("/s/", None, "/u/x/My Project!!/"),
                "/s/memories/projects/my-project-11c655e4ffa559b3/memory",
            ),
            (
                root("/s", None, "/w/..a.b-c_d.."),
                "/s/memories/projects/..a.b-c_d..-f9fde94a8d7fb6a3/memory",
            ),
            (
                root("/s", None, &long),
                "/s/memories/projects/abcabcabcabcabcabcabcabcabcabcabcabcabcabcabcabc-403dcd17b1488fd8/memory",
            ),
            (
                root("/s", None, unicode),
                "/s/memories/projects/n-code-0b8f70f24a7d159a/memory",
            ),
            (
                root("/s", None, "/w/@@@"),
                "/s/memories/projects/project-b963022e93bd0c83/memory",
            ),
            (
                root("/s", None, "/"),
                "/s/memories/projects/project-8a5edab282632443/memory",
            ),
            (
                root("/s", None, "/w/./b/../c"),
                "/s/memories/projects/c-f6da9cdac93d3db8/memory",
            ),
        ];
        for (index, (actual, expected)) in cases.iter().enumerate() {
            assert_eq!(actual, expected, "case {index}");
        }
    }
}
