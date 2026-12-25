//! The functions of node's `os` module that the port needs, one writing for the whole port:
//! `platform`, `arch`, `release`, `tmpdir` and `user_name`. The home directory is
//! [`crate::fsx::home_dir`].
//!
//! The form of `platform`, `arch` and `release` is proven by lanes/t26/node_os_probe.out, that of
//! `user_name` by lanes/t26/user_name_probe.out (node 26.15.0; 24.14.0, which the original pins,
//! is not measured); the records hold no answer itself. The tables of names are those of
//! `node_platform` and `node_arch` in crates/zc-core/src/environment.rs.
//!
//! Read in node's documentation, not probed: the names of the other systems and processors.
//! Read, not probed: `os.release()` throws when `uname` fails. The port's own answer there is
//! the empty text. Read, not probed: `os.userInfo()` throws when the system has no entry for the
//! user. The port's answer there is `None`.

/// Node's name of the system that Rust names `os` (`std::env::consts::OS`).
fn platform_name(os: &str) -> &str {
    match os {
        "windows" => "win32",
        "macos" => "darwin",
        "solaris" | "illumos" => "sunos",
        other => other,
    }
}

/// Node's name of the processor that Rust names `arch` (`std::env::consts::ARCH`).
fn arch_name(arch: &str) -> &str {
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

/// `os.platform()`, the same text as `process.platform`: `linux`, `darwin`.
pub fn platform() -> &'static str {
    platform_name(std::env::consts::OS)
}

/// `os.arch()`, the same text as `process.arch`: `x64`, `arm64`.
pub fn arch() -> &'static str {
    arch_name(std::env::consts::ARCH)
}

/// `os.release()`: the release of the running kernel, as `uname` gives it; empty when `uname`
/// fails.
pub fn release() -> String {
    // SAFETY: `utsname` is a struct of character arrays, for which zeroed bytes are a valid value,
    // and `uname` writes only into the struct it is given, which lives through the call.
    let (status, names) = unsafe {
        let mut names: libc::utsname = std::mem::zeroed();
        (libc::uname(&mut names), names)
    };
    if status < 0 {
        return String::new();
    }
    let bytes: Vec<u8> = names
        .release
        .iter()
        .map(|unit| unit.to_ne_bytes()[0])
        .take_while(|byte| *byte != 0)
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// `os.tmpdir()` over the environment that the caller hands in; this process's own is not asked.
/// The first of `TMPDIR`, `TMP` and `TEMP` that is not empty, else `/tmp`; ONE slash at the end is
/// taken off, but the root stays. Proven by lanes/t23/os_tmpdir_probe.out (node 26.15.0; 24.14.0,
/// which the original pins, is not measured). Node's Windows branch is not ported.
pub fn tmpdir(env: &std::collections::BTreeMap<String, String>) -> String {
    let given = ["TMPDIR", "TMP", "TEMP"]
        .iter()
        .filter_map(|name| env.get(*name))
        .find(|value| !value.is_empty());
    let value = given.map_or("/tmp", String::as_str);
    match value.strip_suffix('/') {
        Some(shorter) if !shorter.is_empty() => shorter.to_string(),
        _ => value.to_string(),
    }
}

/// `os.userInfo().username`: the name of the effective user in the system's user database; `None`
/// when the system has no entry for that user.
pub fn user_name() -> Option<String> {
    // SAFETY: `passwd` is a plain C struct of integers and pointers, for which the all-zero bit
    // pattern is a valid value; getpwuid_r overwrites it before it is read.
    let mut entry: libc::passwd = unsafe { std::mem::zeroed() };
    let mut buffer = vec![0u8; 1024];
    loop {
        let mut found: *mut libc::passwd = std::ptr::null_mut();
        // SAFETY: `entry` and `buffer` outlive the call; the buffer length passed is its real
        // length; `found` receives either null or a pointer to `entry`. geteuid has no
        // preconditions.
        let status = unsafe {
            libc::getpwuid_r(
                libc::geteuid(),
                &mut entry,
                buffer.as_mut_ptr().cast(),
                buffer.len(),
                &mut found,
            )
        };
        if status == libc::ERANGE && buffer.len() < (1 << 20) {
            buffer.resize(buffer.len() * 2, 0);
            continue;
        }
        if status != 0 || found.is_null() || entry.pw_name.is_null() {
            return None;
        }
        // SAFETY: getpwuid_r succeeded, so `pw_name` points to a NUL-terminated string inside
        // `buffer`, which is still alive here; the bytes are copied before `buffer` is dropped.
        let name = unsafe { std::ffi::CStr::from_ptr(entry.pw_name) };
        return Some(name.to_string_lossy().into_owned());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use zc_regex::js_regex::JsRegex;

    /// Every row of node 26.15.0; 24.14.0, which the original pins, is not measured. Nothing is
    /// written below an answer.
    #[test]
    fn the_temporary_directory_is_nodes() {
        let record = include_str!("../../../lanes/t23/os_tmpdir_probe.out");
        let mut wrong = Vec::new();
        let mut played = 0;
        for line in record.lines() {
            let row: Value = serde_json::from_str(line).expect("a row is JSON");
            if row["type"] == "meta" {
                continue;
            }
            let env = serde_json::from_value(row["env"].clone()).expect("the row's variables");
            played += 1;
            let ours = tmpdir(&env);
            if row["answer"] != ours.as_str() {
                wrong.push(format!("{env:?}: {ours:?}"));
            }
        }
        assert_eq!(played, 63);
        assert!(
            wrong.is_empty(),
            "{} wrong: {:?}",
            wrong.len(),
            wrong.first()
        );
    }

    /// Node 26.15.0; 24.14.0, which the original pins, is not measured.
    const RECORD: &str = include_str!("../../../lanes/t26/node_os_probe.out");

    #[test]
    fn each_answer_has_the_form_of_nodes() {
        let mut wrong = Vec::new();
        let mut played = 0;
        for line in RECORD.lines() {
            let row: Value = serde_json::from_str(line).expect("a row is JSON");
            let ours = match row["kind"].as_str().expect("a row has a kind") {
                "meta" => continue,
                "platform" => platform().to_string(),
                "arch" => arch().to_string(),
                "release" => release(),
                other => panic!("a row of an unknown kind: {other}"),
            };
            played += 1;
            let pattern = row["pattern"].as_str().expect("a row has a pattern");
            let regex = JsRegex::new(pattern, "").expect("the pattern compiles");
            if row["matches"] != Value::Bool(regex.is_match(&ours)) {
                wrong.push(row["kind"].to_string());
            }
        }
        assert_eq!(played, 3);
        assert!(wrong.is_empty(), "{wrong:?}");
    }

    /// Node 26.15.0; 24.14.0, which the original pins, is not measured. The row and the messages
    /// say whether a name was answered, never which.
    #[test]
    fn a_name_is_answered_where_node_answers_one() {
        let record = include_str!("../../../lanes/t26/user_name_probe.out");
        let mut played = 0;
        for line in record.lines() {
            let row: Value = serde_json::from_str(line).expect("a row is JSON");
            if row["kind"] != "user-name" {
                continue;
            }
            played += 1;
            let answered = user_name().is_some_and(|name| !name.is_empty());
            assert_eq!(row["answered"], answered);
        }
        assert_eq!(played, 1);
    }

    /// Read in node's documentation, not probed.
    #[test]
    fn systems_and_processors_have_nodes_names() {
        for (rust, node) in [
            ("linux", "linux"),
            ("macos", "darwin"),
            ("windows", "win32"),
            ("solaris", "sunos"),
            ("illumos", "sunos"),
            ("freebsd", "freebsd"),
        ] {
            assert_eq!(platform_name(rust), node);
        }
        for (rust, node) in [
            ("x86_64", "x64"),
            ("aarch64", "arm64"),
            ("x86", "ia32"),
            ("loongarch64", "loong64"),
            ("powerpc64", "ppc64"),
            ("powerpc", "ppc"),
            ("riscv64", "riscv64"),
        ] {
            assert_eq!(arch_name(rust), node);
        }
    }

    /// The row says that node's answer is the text of the kernel's file without its line end.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_release_is_the_kernels() {
        let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease");
        let kernel = kernel.expect("the kernel's file is read");
        assert!(
            release() == kernel.trim_end_matches('\n'),
            "not the kernel's release"
        );
    }
}
