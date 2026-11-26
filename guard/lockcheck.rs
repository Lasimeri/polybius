// Build-time dependency gate (layer 2 of the guard, see guard/README.md).
//
// Included with `include!` by the build scripts of `zc-term` and `polybius`. `zc_lock_check()`
// reads the nearest Cargo.lock above the crate being built (so a lane worktree checks its own
// lock) and fails the build unless every package is either a workspace crate or a crates.io
// package named in guard/allow.txt, and no package matches guard/banned.txt.
//
// Contract: panics with the full list of violations; prints the rerun trigger for the lock.

const ZC_REGISTRY: &str = "registry+https://github.com/rust-lang/crates.io-index";

fn zc_is_banned(name: &str, banned: &[(bool, &str)]) -> bool {
    banned
        .iter()
        .any(|&(exact, rule)| if exact { name == rule } else { name.starts_with(rule) })
}

fn zc_quoted(line: &str) -> Option<&str> {
    let start = line.find('"')? + 1;
    let end = line.rfind('"')?;
    (end >= start).then(|| &line[start..end])
}

fn zc_judge(name: &str, source: Option<&str>, allow: &[&str], banned: &[(bool, &str)]) -> Option<String> {
    if zc_is_banned(name, banned) {
        return Some(format!("{name}: banned terminal crate"));
    }
    match source {
        None if name.starts_with("zc-") || name == "polybius" || name == "xksm" => None,
        None => Some(format!("{name}: path package that is not a workspace crate")),
        Some(src) if src != ZC_REGISTRY => Some(format!("{name}: source {src} is not crates.io")),
        Some(_) if !allow.contains(&name) => Some(format!("{name}: not in guard/allow.txt")),
        Some(_) => None,
    }
}

fn zc_lock_check() {
    let manifest_dir = std::path::PathBuf::from(
        std::env::var("CARGO_MANIFEST_DIR").expect("zc lock check: CARGO_MANIFEST_DIR is unset"),
    );
    let lock = manifest_dir
        .ancestors()
        .map(|dir| dir.join("Cargo.lock"))
        .find(|path| path.is_file())
        .unwrap_or_else(|| panic!("zc lock check: no Cargo.lock above {}", manifest_dir.display()));
    println!("cargo:rerun-if-changed={}", lock.display());

    let allow: Vec<&str> = include_str!("allow.txt")
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect();
    let banned: Vec<(bool, &str)> = include_str!("banned.txt")
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            let (kind, name) = line
                .split_once(' ')
                .unwrap_or_else(|| panic!("zc lock check: malformed banned.txt line: {line}"));
            (kind == "exact", name.trim())
        })
        .collect();
    assert!(!allow.is_empty() && !banned.is_empty(), "zc lock check: empty allow or banned list");

    let text = std::fs::read_to_string(&lock)
        .unwrap_or_else(|err| panic!("zc lock check: cannot read {}: {err}", lock.display()));
    let mut violations = Vec::new();
    let mut packages = 0usize;
    let mut name: Option<&str> = None;
    let mut source: Option<&str> = None;
    for line in text.lines().chain(std::iter::once("[[package]]")) {
        if line == "[[package]]" {
            if let Some(n) = name.take() {
                packages += 1;
                violations.extend(zc_judge(n, source.take(), &allow, &banned));
            }
            source = None;
        } else if line.starts_with("name = ") {
            name = zc_quoted(line);
        } else if line.starts_with("source = ") {
            source = zc_quoted(line);
        }
    }
    assert!(packages > 0, "zc lock check: {} lists no packages", lock.display());
    if !violations.is_empty() {
        panic!(
            "zc lock check: {} of {packages} packages in {} are refused:\n  {}",
            violations.len(),
            lock.display(),
            violations.join("\n  ")
        );
    }
}
