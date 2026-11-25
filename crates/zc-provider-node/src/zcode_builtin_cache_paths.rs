//! Port of `packages/provider-node/src/zcode-builtin-cache-paths.ts`: where the active release
//! of the ZCode Built-in configuration is cached for one platform, app version and control
//! plane endpoint.
//!
//! Differences from the TypeScript:
//! - `node:path` `join` is the private [`join_path`] (POSIX `join` followed by `normalize`, which
//!   is what Node does on Linux and macOS; the port has no Windows target).
//! - `node:crypto` `createHash("sha256")` is `ring::digest` ([`sha256_hex`]); `new URL` is
//!   `zc_net::url::Url`, whose parse failure is reported with the message `Invalid URL` that the
//!   `TypeError` of `new URL` carries.
//! - `process.platform` and `process.arch` are read from `std::env::consts` and mapped to the
//!   Node names first ([`node_platform`], [`node_arch`]).
//! - The errors are plain messages (`String`), as the TypeScript throws bare `Error`s.

use ring::digest;
use zc_json::number::is_js_whitespace;
use zc_libs::codec::hex_encode;
use zc_net::url::Url;

/// The Node name of an operating system (`process.platform`), from a Rust `std::env::consts::OS`.
/// Node's `win32` is `windows` here, which is the name the original maps it to.
fn node_platform(os: &str) -> &str {
    match os {
        "macos" | "ios" => "darwin",
        "solaris" | "illumos" => "sunos",
        other => other,
    }
}

/// The Node name of a CPU architecture (`process.arch`), from a Rust `std::env::consts::ARCH`.
fn node_arch(arch: &str) -> &str {
    match arch {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        "x86" => "ia32",
        "loongarch64" => "loong64",
        "powerpc64" => "ppc64",
        "powerpc" => "ppc",
        other => other,
    }
}

/// `<platform>-<arch>` as the control plane names it: `windows`, `linux`, `darwin` and the
/// architectures `aarch64` and `x86_64`.
fn client_platform(os: &str, arch: &str) -> String {
    let arch = match node_arch(arch) {
        "arm64" => "aarch64",
        "x64" => "x86_64",
        other => other,
    };
    format!("{}-{arch}", node_platform(os))
}

/// The client platform string the control plane receives (`linux-x86_64`, `darwin-aarch64`).
pub fn resolve_zcode_builtin_client_platform() -> String {
    client_platform(std::env::consts::OS, std::env::consts::ARCH)
}

/// What decides where the cache lives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZCodeBuiltinCachePathOptions {
    /// The root of the environment's configuration directory.
    pub environment_config_root: String,
    /// The client platform (one path segment).
    pub platform: String,
    /// The app version (one path segment).
    pub app_version: String,
    /// The origin of the ZCode control plane.
    pub zcode_endpoint_origin: String,
}

/// The two files of one cache directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZCodeBuiltinCachePaths {
    /// The active release (and last known good).
    pub active_file_path: String,
    /// The refresh control file.
    pub control_file_path: String,
}

/// Separates Active/LKG by platform and app version; the path itself is the compatibility scope.
pub fn resolve_zcode_builtin_cache_paths(
    options: &ZCodeBuiltinCachePathOptions,
) -> Result<ZCodeBuiltinCachePaths, String> {
    let platform = normalize_segment(&options.platform, "platform")?;
    let app_version = normalize_segment(&options.app_version, "appVersion")?;
    let endpoint_key = create_zcode_builtin_endpoint_key(&options.zcode_endpoint_origin)?;
    let directory = join_path(&[
        &options.environment_config_root,
        "runtime",
        "provider",
        &platform,
        &app_version,
        &endpoint_key,
    ]);
    Ok(ZCodeBuiltinCachePaths {
        active_file_path: join_path(&[&directory, "zcode-builtin.json"]),
        control_file_path: join_path(&[&directory, "zcode-builtin-refresh.json"]),
    })
}

/// Normalizes the origin of the ZCode control plane and maps it to a safe, stable cache path
/// segment whose collision risk is negligible.
pub fn create_zcode_builtin_endpoint_key(zcode_endpoint_origin: &str) -> Result<String, String> {
    let normalized = normalize_zcode_builtin_endpoint_origin(zcode_endpoint_origin)?;
    let digest = sha256_hex(normalized.as_bytes());
    Ok(format!("endpoint-{}", &digest[..32]))
}

/// The origin (`scheme://host[:port]`) of an HTTP(S) endpoint URL.
pub fn normalize_zcode_builtin_endpoint_origin(value: &str) -> Result<String, String> {
    let normalized = value.trim_matches(is_js_whitespace);
    if normalized.is_empty() {
        return Err("ZCode Built-in Endpoint Origin 不能为空".to_string());
    }
    let url = Url::parse(normalized).map_err(|_| "Invalid URL".to_string())?;
    if url.scheme() != "http" && url.scheme() != "https" {
        return Err("ZCode Built-in Endpoint Origin 只支持 HTTP(S)".to_string());
    }
    Ok(url.origin())
}

fn normalize_segment(value: &str, name: &str) -> Result<String, String> {
    let normalized = value.trim_matches(is_js_whitespace);
    if normalized.is_empty()
        || normalized == "."
        || normalized == ".."
        || normalized.contains(['\\', '/'])
    {
        return Err(format!("ZCode Built-in {name} 不是合法路径段"));
    }
    Ok(normalized.to_string())
}

/// `createHash("sha256").update(data).digest("hex")`.
pub(crate) fn sha256_hex(data: &[u8]) -> String {
    hex_encode(digest::digest(&digest::SHA256, data).as_ref())
}

/// `path.join(...parts)` of Node on a POSIX system: the non-empty parts joined with `/`, then
/// normalized (`.` and empty segments dropped, `..` resolved, a trailing `/` kept).
pub(crate) fn join_path(parts: &[&str]) -> String {
    let joined: Vec<&str> = parts
        .iter()
        .copied()
        .filter(|part| !part.is_empty())
        .collect();
    if joined.is_empty() {
        return ".".to_string();
    }
    normalize_path(&joined.join("/"))
}

/// `path.posix.normalize`.
pub(crate) fn normalize_path(path: &str) -> String {
    let absolute = path.starts_with('/');
    let trailing_separator = path.ends_with('/');
    let mut stack: Vec<&str> = Vec::new();
    for segment in path.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                if stack.last().is_some_and(|last| *last != "..") {
                    stack.pop();
                } else if !absolute {
                    stack.push("..");
                }
            }
            other => stack.push(other),
        }
    }
    let body = stack.join("/");
    if body.is_empty() {
        return if absolute {
            "/".to_string()
        } else if trailing_separator {
            "./".to_string()
        } else {
            ".".to_string()
        };
    }
    let body = if trailing_separator {
        format!("{body}/")
    } else {
        body
    };
    if absolute { format!("/{body}") } else { body }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(root: &str) -> ZCodeBuiltinCachePathOptions {
        ZCodeBuiltinCachePathOptions {
            environment_config_root: root.to_string(),
            platform: "linux-x86_64".to_string(),
            app_version: "1.2.3".to_string(),
            zcode_endpoint_origin: "https://api.z.ai".to_string(),
        }
    }

    const KEY: &str = "endpoint-4a5b20f59185f5894b0afe28a913d777";

    // Every expected value below is printed by the original under bun (lanes/s04/probe_paths.ts).
    #[test]
    fn sha256_matches_the_fips_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn origins_are_normalized_like_new_url() {
        let cases = [
            ("https://api.z.ai", "https://api.z.ai"),
            ("  https://API.Z.AI:443/path?x=1#h  ", "https://api.z.ai"),
            ("http://localhost:8080/", "http://localhost:8080"),
            ("http://127.0.0.1:80", "http://127.0.0.1"),
            ("https://[::1]:8443/x", "https://[::1]:8443"),
        ];
        for (input, expected) in cases {
            assert_eq!(
                normalize_zcode_builtin_endpoint_origin(input),
                Ok(expected.to_string()),
                "{input}"
            );
        }
    }

    #[test]
    fn origins_that_are_not_http_are_rejected_with_the_reference_messages() {
        for input in ["ftp://example.com", "file:///tmp/x", "mailto:a@b.c"] {
            assert_eq!(
                normalize_zcode_builtin_endpoint_origin(input),
                Err("ZCode Built-in Endpoint Origin 只支持 HTTP(S)".to_string()),
                "{input}"
            );
        }
        for input in ["", "   "] {
            assert_eq!(
                normalize_zcode_builtin_endpoint_origin(input),
                Err("ZCode Built-in Endpoint Origin 不能为空".to_string())
            );
        }
        for input in ["not a url", "example.com"] {
            assert_eq!(
                normalize_zcode_builtin_endpoint_origin(input),
                Err("Invalid URL".to_string()),
                "{input}"
            );
        }
    }

    #[test]
    fn endpoint_keys_hash_the_normalized_origin() {
        assert_eq!(
            create_zcode_builtin_endpoint_key("https://api.z.ai"),
            Ok(KEY.to_string())
        );
        assert_eq!(
            create_zcode_builtin_endpoint_key("HTTPS://API.Z.AI:443/other"),
            Ok(KEY.to_string())
        );
        assert_eq!(
            create_zcode_builtin_endpoint_key("http://localhost:8080"),
            Ok("endpoint-a76d8c3e94eba61fc46b5cc05fc51e5f".to_string())
        );
    }

    #[test]
    fn cache_paths_are_joined_and_normalized_like_node_path_join() {
        let cases = [
            ("/home/u/.zcode/", "/home/u/.zcode"),
            ("/a/./b/../c//d", "/a/c/d"),
            ("rel/../..", ".."),
            ("", ""),
        ];
        for (root, base) in cases {
            let directory = if base.is_empty() {
                String::new()
            } else {
                format!("{base}/")
            };
            let paths = resolve_zcode_builtin_cache_paths(&options(root));
            let expected_dir = format!("{directory}runtime/provider/linux-x86_64/1.2.3/{KEY}");
            assert_eq!(
                paths,
                Ok(ZCodeBuiltinCachePaths {
                    active_file_path: format!("{expected_dir}/zcode-builtin.json"),
                    control_file_path: format!("{expected_dir}/zcode-builtin-refresh.json"),
                }),
                "root {root:?}"
            );
        }
    }

    #[test]
    fn path_segments_are_trimmed_and_checked() {
        let mut bad = options("/r");
        for platform in ["", " ", ".", "..", "a/b", "a\\b"] {
            bad.platform = platform.to_string();
            assert_eq!(
                resolve_zcode_builtin_cache_paths(&bad),
                Err("ZCode Built-in platform 不是合法路径段".to_string()),
                "{platform:?}"
            );
        }
        bad.platform = " ok ".to_string();
        let paths = resolve_zcode_builtin_cache_paths(&bad);
        assert!(
            paths.is_ok_and(|paths| paths.active_file_path.contains("/provider/ok/1.2.3/")),
            "a padded segment is trimmed"
        );
        let mut version = options("/r");
        version.app_version = "1/2".to_string();
        assert_eq!(
            resolve_zcode_builtin_cache_paths(&version),
            Err("ZCode Built-in appVersion 不是合法路径段".to_string())
        );
        let mut endpoint = options("/r");
        endpoint.zcode_endpoint_origin = "x".to_string();
        assert_eq!(
            resolve_zcode_builtin_cache_paths(&endpoint),
            Err("Invalid URL".to_string())
        );
    }

    #[test]
    fn join_matches_node_path_join() {
        let cases: [(&[&str], &str); 7] = [
            (&["/a/b/", "runtime"], "/a/b/runtime"),
            (&["", "runtime"], "runtime"),
            (&["", ""], "."),
            (&["/", ""], "/"),
            (&["a", "..", ".."], ".."),
            (&["/..", "x"], "/x"),
            (&["a//b/", "c/"], "a/b/c/"),
        ];
        for (parts, expected) in cases {
            assert_eq!(join_path(parts), expected, "{parts:?}");
        }
    }

    #[test]
    fn client_platform_uses_the_control_plane_names() {
        let cases = [
            (("linux", "x86_64"), "linux-x86_64"),
            (("macos", "aarch64"), "darwin-aarch64"),
            (("windows", "x86_64"), "windows-x86_64"),
            (("linux", "riscv64"), "linux-riscv64"),
            (("linux", "x86"), "linux-ia32"),
        ];
        for ((os, arch), expected) in cases {
            assert_eq!(client_platform(os, arch), expected);
        }
        let host = resolve_zcode_builtin_client_platform();
        assert!(host.contains('-'), "{host}");
    }
}
