//! Port of `apps/zcode-cli/packages/adapters/src/plugins/zip-source.ts`: a plugin source that is a
//! zip archive behind an address: download within limits, check, extract into a temporary
//! directory, find the plugin's root in it.
//!
//! Differences: the archive is read by `zc_libs::zip` (the port of the yauzl package the original
//! uses). The input names the HTTP client and the directory for temporary files; without them it
//! is the original's client (`createNodeWebFetchHttpClientAdapter` over the process environment)
//! and `os.tmpdir()`. `PluginZipDownloadError` is `PluginErrorKind::ZipDownload`. The temporary
//! directory is `polybius-plugin-zip-XXXXXX`, this program's own name (the original's starts with
//! `zcode-plugin-zip-`).

use std::fs;
use std::sync::Arc;

use serde_json::Value;
use zc_contracts::interfaces::http_client_port::{
    HttpClientErrorCode, HttpClientMethod, HttpClientPort, HttpClientRedirectPolicy,
    HttpClientRequest, HttpClientRunOptions,
};
use zc_libs::zip::{ZipArchive, ZipEntry, ZipError, ZipOptions};
use zc_net::url::Url;
use zc_rt::CancelToken;

use super::helpers::{
    append_plugin_source_cleanup_error, cleanup_plugin_source_best_effort, directory_exists,
    file_exists, make_directories, make_temporary_directory, relative, remove_path,
    throw_if_aborted,
};
use super::source_errors::{PluginError, PluginErrorKind};
use crate::exec::execution_utils::node_tmpdir;
use crate::http::index::{NodeHttpClientAdapterOptions, create_node_web_fetch_http_client_adapter};
use crate::skills::roots::{dirname, join, resolve_path};

const ZIP_DOWNLOAD_MAX_BYTES: i64 = 200 * 1024 * 1024;
const ZIP_EXTRACT_MAX_BYTES: usize = 500 * 1024 * 1024;
const ZIP_MAX_ENTRIES: usize = 20_000;
const ZIP_MAX_SINGLE_FILE_BYTES: u64 = 50 * 1024 * 1024;
const ZIP_MAX_REDIRECTS: usize = 5;
const ZIP_DOWNLOAD_TIMEOUT_MS: i64 = 180_000;
const ZIP_TEMP_PREFIX: &str = "polybius-plugin-zip-";
const ZIP_DENIED_HEADERS: [&str; 4] = [
    "authorization",
    "cookie",
    "proxy-authorization",
    "set-cookie",
];

/// An extracted source. The caller calls `cleanup` when it has copied what it needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedZipPluginSourceRoot {
    /// The plugin's root.
    pub path: String,
    temp_root: String,
}

impl ResolvedZipPluginSourceRoot {
    /// Removes the temporary directory.
    pub fn cleanup(&self) -> Result<(), PluginError> {
        remove_path(&self.temp_root)
    }

    /// The same source with another directory in it as the root.
    pub fn with_path(self, path: String) -> ResolvedZipPluginSourceRoot {
        ResolvedZipPluginSourceRoot { path, ..self }
    }
}

/// What [`resolve_http_zip_source`] fetches.
#[derive(Clone, Default)]
pub struct ResolveHttpZipSourceInput {
    /// The request headers.
    pub headers: Option<Vec<(String, String)>>,
    /// The plugin's directory inside the archive.
    pub path: Option<String>,
    /// The archive must have exactly one top-level entry.
    pub require_single_root: bool,
    /// The digest the archive must have.
    pub sha256: Option<String>,
    /// Go into a single top-level directory (default on).
    pub strip_root: Option<bool>,
    /// The address.
    pub url: String,
    /// The HTTP client.
    pub client: Option<Arc<dyn HttpClientPort>>,
    /// The directory for temporary files.
    pub temp_dir: Option<String>,
}

/// [`resolve_http_zip_source`] for a declared zip source, whose digest is required.
pub fn resolve_zip_plugin_source(
    input: &ResolveHttpZipSourceInput,
    cancel: &CancelToken,
) -> Result<ResolvedZipPluginSourceRoot, PluginError> {
    validate_zip_source_input(input)?;
    resolve_http_zip_source(
        &ResolveHttpZipSourceInput {
            require_single_root: false,
            ..input.clone()
        },
        cancel,
    )
}

/// Downloads, checks and extracts an archive. After an error nothing is left on the disk.
pub fn resolve_http_zip_source(
    input: &ResolveHttpZipSourceInput,
    cancel: &CancelToken,
) -> Result<ResolvedZipPluginSourceRoot, PluginError> {
    validate_zip_download_url(&input.url)?;
    validate_zip_headers(input.headers.as_deref())?;
    if let Some(path) = &input.path {
        normalize_zip_relative_path(path)?;
    }
    if let Some(sha256) = &input.sha256 {
        validate_sha256(sha256)?;
    }
    let temp_dir = input
        .temp_dir
        .clone()
        .unwrap_or_else(|| node_tmpdir(&zc_shared::port_env::process_env()));
    let temp_root = make_temporary_directory(&join(&temp_dir, ZIP_TEMP_PREFIX))?;
    match fetch_and_extract(input, &join(&temp_root, "extract"), cancel) {
        Ok(path) => Ok(ResolvedZipPluginSourceRoot { path, temp_root }),
        Err(error) => {
            let cleanup_error = cleanup_plugin_source_best_effort(|| remove_path(&temp_root));
            Err(append_plugin_source_cleanup_error(
                error,
                cleanup_error.as_ref(),
            ))
        }
    }
}

fn fetch_and_extract(
    input: &ResolveHttpZipSourceInput,
    extract_root: &str,
    cancel: &CancelToken,
) -> Result<String, PluginError> {
    throw_if_aborted(cancel)?;
    let zip_bytes = download_zip_archive(input, cancel)?;
    if let Some(expected) = input.sha256.as_ref().map(|sha256| sha256.to_lowercase()) {
        let actual = sha256_hex(&zip_bytes);
        if actual != expected {
            return Err(PluginError::new(format!(
                "Plugin zip sha256 mismatch: expected={expected}, actual={actual}"
            )));
        }
    }
    let top_level_segments = extract_zip_archive(zip_bytes, extract_root, cancel)?;
    resolve_zip_root(input, extract_root, &top_level_segments)
}

/// `createHash("sha256").update(bytes).digest("hex")`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, bytes);
    let digits = digest.as_ref().iter();
    digits.map(|byte| format!("{byte:02x}")).collect()
}

/// The digest of a declared zip source.
pub fn read_zip_plugin_source_sha256(source: Option<&Value>) -> Option<String> {
    let source = source.filter(|source| is_zip_plugin_url_source(source))?;
    source["sha256"].as_str().map(str::to_string)
}

/// `{ source: "url", type: "zip", url, sha256 }`.
pub fn is_zip_plugin_url_source(source: &Value) -> bool {
    let text = |key: &str| source.get(key).and_then(Value::as_str);
    text("source") == Some("url")
        && text("type") == Some("zip")
        && text("url").is_some()
        && text("sha256").is_some()
}

fn validate_zip_source_input(input: &ResolveHttpZipSourceInput) -> Result<(), PluginError> {
    validate_zip_download_url(&input.url)?;
    validate_sha256(input.sha256.as_deref().unwrap_or_default())?;
    validate_zip_headers(input.headers.as_deref())?;
    if let Some(path) = &input.path {
        normalize_zip_relative_path(path)?;
    }
    Ok(())
}

fn validate_sha256(sha256: &str) -> Result<(), PluginError> {
    if sha256.len() == 64 && sha256.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Ok(());
    }
    Err(PluginError::new(
        "Plugin zip source sha256 must be a 64 character hex string",
    ))
}

fn download_zip_archive(
    input: &ResolveHttpZipSourceInput,
    cancel: &CancelToken,
) -> Result<Vec<u8>, PluginError> {
    // The proxy of the user's shell counts here as for every other fetch of the program.
    let client = input.client.clone().unwrap_or_else(|| {
        create_node_web_fetch_http_client_adapter(NodeHttpClientAdapterOptions {
            env: Some(zc_shared::port_env::process_env()),
            max_response_bytes: Some(ZIP_DOWNLOAD_MAX_BYTES),
            timeout_ms: Some(ZIP_DOWNLOAD_TIMEOUT_MS),
            ..NodeHttpClientAdapterOptions::default()
        })
    });
    let mut current_url = input.url.clone();
    let mut current_headers = input.headers.clone();
    for _ in 0..=ZIP_MAX_REDIRECTS {
        throw_if_aborted(cancel)?;
        let parsed_url = validate_zip_download_url(&current_url)?;
        let request = HttpClientRequest {
            url: current_url.clone(),
            method: Some(HttpClientMethod::Get),
            headers: current_headers.clone(),
            body: None,
            timeout_ms: None,
            max_response_bytes: Some(ZIP_DOWNLOAD_MAX_BYTES),
            redirect: Some(HttpClientRedirectPolicy::Manual),
            egress_policy: None,
            trace: None,
        };
        let response = client
            .request(&request, &HttpClientRunOptions::default(), cancel)
            .map_err(|error| match error.code {
                HttpClientErrorCode::Cancelled => {
                    PluginError::of_kind(PluginErrorKind::Cancelled, error.message)
                }
                _ => PluginError::new(error.message),
            })?;

        if [301, 302, 303, 307, 308].contains(&response.status) {
            let location = response
                .headers
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case("location"))
                .map(|(_, value)| value.as_str())
                .filter(|location| !location.is_empty())
                .ok_or_else(|| {
                    PluginError::new(format!(
                        "Plugin zip download redirect is missing Location header: {current_url}"
                    ))
                })?;
            let redirect_url = parsed_url
                .join(location)
                .map_err(|_| PluginError::new("Invalid URL"))?;
            // The headers a marketplace declares are not for another origin.
            if redirect_url.origin() != parsed_url.origin() {
                current_headers = None;
            }
            current_url = redirect_url.href();
            continue;
        }

        if !(200..300).contains(&response.status) {
            return Err(PluginError::of_kind(
                PluginErrorKind::ZipDownload {
                    status: u16::try_from(response.status).ok(),
                    url: current_url,
                },
                format!(
                    "Failed to download plugin zip: {} {}",
                    response.status, response.status_text
                ),
            ));
        }
        return Ok(response.body);
    }
    Err(PluginError::new(format!(
        "Plugin zip download exceeded redirect limit: {}",
        input.url
    )))
}

/// Extracts an archive from memory; the names at its top level in the order they appear.
fn extract_zip_archive(
    archive_bytes: Vec<u8>,
    target_root: &str,
    cancel: &CancelToken,
) -> Result<Vec<String>, PluginError> {
    make_directories(target_root)?;
    let options = ZipOptions {
        validate_entry_sizes: true,
        ..ZipOptions::default()
    };
    let mut archive = ZipArchive::from_bytes(archive_bytes, &options).map_err(zip_error)?;
    let mut top_level_segments: Vec<String> = Vec::new();
    let mut entry_count = 0;
    let mut extracted_bytes = 0;
    while let Some(entry) = archive.next_entry().map_err(zip_error)? {
        throw_if_aborted(cancel)?;
        entry_count += 1;
        if entry_count > ZIP_MAX_ENTRIES {
            return Err(PluginError::new(format!(
                "Plugin zip has too many entries: {entry_count}/{ZIP_MAX_ENTRIES}"
            )));
        }
        let normalized_path = normalize_zip_relative_path(&entry.file_name)?;
        let segment = normalized_path.split('/').next().unwrap_or(normalized_path);
        if !top_level_segments.iter().any(|known| known == segment) {
            top_level_segments.push(segment.to_string());
        }
        let target_path = resolve_zip_path_within(target_root, normalized_path)?;
        if classify_zip_entry(&entry)? == ZipEntryKind::Directory {
            make_directories(&target_path)?;
            continue;
        }
        if entry.uncompressed_size > ZIP_MAX_SINGLE_FILE_BYTES {
            return Err(PluginError::new(format!(
                "Plugin zip entry exceeds single file limit: {}",
                entry.file_name
            )));
        }
        let bytes = archive
            .read_entry_cancellable(&entry, ZIP_MAX_SINGLE_FILE_BYTES, cancel)
            .map_err(zip_error)?;
        extracted_bytes += bytes.len();
        if extracted_bytes > ZIP_EXTRACT_MAX_BYTES {
            return Err(PluginError::new(format!(
                "Plugin zip extracted content exceeds limit: \
                 {extracted_bytes}/{ZIP_EXTRACT_MAX_BYTES}"
            )));
        }
        make_directories(&dirname(&target_path))?;
        fs::write(&target_path, bytes)
            .map_err(|error| PluginError::system(&error, "open", &target_path))?;
    }
    Ok(top_level_segments)
}

fn zip_error(error: ZipError) -> PluginError {
    if error.is_cancelled() {
        return PluginError::cancelled();
    }
    PluginError::new(error.to_string())
}

fn resolve_zip_root(
    input: &ResolveHttpZipSourceInput,
    extract_root: &str,
    top_level_segments: &[String],
) -> Result<String, PluginError> {
    if input.require_single_root && top_level_segments.len() != 1 {
        return Err(PluginError::new(format!(
            "Plugin zip must contain exactly one top-level directory: {}",
            top_level_segments.len()
        )));
    }
    if let Some(path) = &input.path {
        let requested = resolve_zip_path_within(extract_root, normalize_zip_relative_path(path)?)?;
        if !directory_exists(&requested) {
            return Err(PluginError::new(format!(
                "Plugin zip source subdirectory does not exist: {path}"
            )));
        }
        return Ok(requested);
    }
    if has_plugin_manifest(extract_root) {
        return Ok(extract_root.to_string());
    }
    if input.strip_root != Some(false)
        && let [segment] = top_level_segments
    {
        let candidate = resolve_zip_path_within(extract_root, segment)?;
        if directory_exists(&candidate) {
            return Ok(candidate);
        }
    }
    if !directory_exists(extract_root) {
        return Err(PluginError::new(
            "Plugin zip did not extract a plugin root directory",
        ));
    }
    Ok(extract_root.to_string())
}

fn has_plugin_manifest(root_path: &str) -> bool {
    [".zcode-plugin", ".claude-plugin", ".codex-plugin"]
        .iter()
        .any(|directory| file_exists(&join(root_path, &format!("{directory}/plugin.json"))))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ZipEntryKind {
    Directory,
    File,
}

fn classify_zip_entry(entry: &ZipEntry) -> Result<ZipEntryKind, PluginError> {
    let refused = |what: &str| Err(PluginError::new(format!("{what}: {}", entry.file_name)));
    if entry.is_encrypted() {
        return refused("Encrypted plugin zip entries are not supported");
    }
    match entry.unix_file_type() {
        0o120000 => refused("Plugin zip entry symlinks are not supported"),
        0o040000 => Ok(ZipEntryKind::Directory),
        0 | 0o100000 if entry.file_name.ends_with('/') => Ok(ZipEntryKind::Directory),
        0 | 0o100000 => Ok(ZipEntryKind::File),
        _ => refused("Unsupported plugin zip entry type"),
    }
}

/// The path without its trailing slashes; an error for anything but plain names below the root.
fn normalize_zip_relative_path(path: &str) -> Result<&str, PluginError> {
    let normalized = path.trim_end_matches('/');
    let mut bytes = path.bytes();
    let has_drive =
        bytes.next().is_some_and(|byte| byte.is_ascii_alphabetic()) && bytes.next() == Some(b':');
    let safe = !path.contains(['\0', '\\'])
        && !path.starts_with('/')
        && !has_drive
        && normalized
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..");
    if safe {
        return Ok(normalized);
    }
    Err(unsafe_path(path))
}

fn unsafe_path(path: &str) -> PluginError {
    PluginError::new(format!("Unsafe plugin zip path: {path}"))
}

fn resolve_zip_path_within(root_path: &str, relative_path: &str) -> Result<String, PluginError> {
    let target = resolve_path(root_path, relative_path);
    let rel = relative(root_path, &target);
    if rel.is_empty() || rel == ".." || rel.starts_with("../") {
        return Err(unsafe_path(relative_path));
    }
    Ok(target)
}

fn validate_zip_headers(headers: Option<&[(String, String)]>) -> Result<(), PluginError> {
    for (key, _) in headers.unwrap_or_default() {
        if ZIP_DENIED_HEADERS.contains(&key.to_lowercase().as_str()) {
            return Err(PluginError::new(format!(
                "Plugin zip source header is not allowed: {key}"
            )));
        }
    }
    Ok(())
}

/// The address of an archive: https, or http on this machine.
fn validate_zip_download_url(value: &str) -> Result<Url, PluginError> {
    let url = Url::parse(value)
        .map_err(|_| PluginError::new(format!("Plugin zip source URL is invalid: {value}")))?;
    if url.scheme() == "https" || (url.scheme() == "http" && is_loopback_host(url.hostname())) {
        return Ok(url);
    }
    Err(PluginError::new(format!(
        "Plugin zip source URL must be HTTPS: {value}"
    )))
}

fn is_loopback_host(hostname: &str) -> bool {
    let normalized = hostname.to_lowercase();
    ["localhost", "::1", "[::1]"].contains(&normalized.as_str())
        || normalized
            .parse::<std::net::Ipv4Addr>()
            .is_ok_and(|address| address.is_loopback())
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    use serde_json::json;

    use super::*;
    use crate::plugins::helpers::probe::{RecordedClient, SourcesCase, rows};

    #[test]
    fn archives_are_fetched_and_extracted_as_in_the_original() {
        for case in SourcesCase::all("zip", 69) {
            let client = Arc::new(RecordedClient::new(&case.row["answers"]));
            let recorded = &case.row["input"];
            let text = |key: &str| recorded[key].as_str().map(str::to_string);
            let input = ResolveHttpZipSourceInput {
                headers: recorded["headers"].as_object().map(|headers| {
                    let text = |value: &Value| value.as_str().expect("a text").to_string();
                    headers
                        .iter()
                        .map(|(name, value)| (name.clone(), text(value)))
                        .collect()
                }),
                path: text("path"),
                require_single_root: recorded["requireSingleRoot"] == true,
                sha256: text("sha256"),
                strip_root: recorded["stripRoot"].as_bool(),
                url: text("url").expect("an address"),
                client: Some(client.clone()),
                temp_dir: Some(case.path("")),
            };
            let cancel = CancelToken::new();
            let resolved = if case.name().starts_with("strict") {
                resolve_zip_plugin_source(&input, &cancel)
            } else {
                resolve_http_zip_source(&input, &cancel)
            };
            case.assert_source(resolved, &client);
        }
    }

    #[test]
    fn a_declared_digest_is_read_as_in_the_original() {
        for (input, expected) in rows("readZipPluginSourceSha256", 8) {
            let digest = read_zip_plugin_source_sha256(Some(&input));
            assert_eq!(json!(digest), expected, "{input}");
        }
        assert_eq!(read_zip_plugin_source_sha256(None), None);
    }

    /// The program's own HTTP client against a server of this test: the redirect is not followed
    /// by the client, and the archive of the second answer is extracted.
    #[test]
    fn the_default_client_follows_a_redirect_step_by_step() {
        let case = SourcesCase::all("zip", 69)
            .into_iter()
            .find(|case| case.name() == "plain")
            .expect("the plain case");
        let archive = RecordedClient::archive(&case.row["answers"]["https://h.test/p.zip"]);
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let address = listener.local_addr().expect("an address");
        let server = std::thread::spawn(move || {
            let mut paths = Vec::new();
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().expect("a connection");
                let mut head = Vec::new();
                let mut byte = [0; 1];
                while !head.ends_with(b"\r\n\r\n") {
                    stream.read_exact(&mut byte).expect("a request head");
                    head.push(byte[0]);
                }
                let head = String::from_utf8_lossy(&head).into_owned();
                let path = head.split(' ').nth(1).expect("a path").to_string();
                let answer = if path == "/first" {
                    b"HTTP/1.1 302 Found\r\nLocation: /second\r\nContent-Length: 0\r\nConnection: \
                      close\r\n\r\n"
                        .to_vec()
                } else {
                    let length = archive.len();
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n"
                    );
                    [head.as_bytes(), &archive].concat()
                };
                stream.write_all(&answer).expect("an answer");
                paths.push(path);
            }
            paths
        });
        let resolved = resolve_http_zip_source(
            &ResolveHttpZipSourceInput {
                url: format!("http://{address}/first"),
                temp_dir: Some(case.path("")),
                ..ResolveHttpZipSourceInput::default()
            },
            &CancelToken::new(),
        )
        .expect("an extracted source");
        assert!(file_exists(&join(&resolved.path, "plugin.txt")));
        resolved.cleanup().expect("a removed directory");
        assert_eq!(server.join().expect("the server"), ["/first", "/second"]);
    }
}
