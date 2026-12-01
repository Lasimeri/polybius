//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/generated/bash-command-registry.ts`:
//! the command registry generated from `@withfig/autocomplete` 2.692.3 (subcommands and options
//! of about 1,900 executables), used to find a stable command prefix for permission rules.
//!
//! The data is the original's table as JSON (`bash_command_registry.json` beside this module,
//! 1,906,184 bytes, the object literal of the original's line 9, extracted by the coordinator),
//! embedded with `include_str!` (+1,908,736 bytes of release binary, measured).
//!
//! A lookup needs one entry, and every Bash result asks for one (the safe command name of its
//! telemetry), so the table is not parsed as a whole: the first lookup indexes the top-level
//! object with one byte scan (key -> span of its value), and a node is parsed from its span when
//! it is first asked for. The test compares every lazily parsed node with the full parse
//! (`parse_bash_command_registry`).

use std::collections::HashMap;
use std::sync::OnceLock;

use serde_json::Value;

pub const BASH_COMMAND_REGISTRY_VERSION: &str = "fig-2.692.3";
pub const BASH_COMMAND_REGISTRY_HASH: &str =
    "1b0d34b4f4fadc4dafab139702e8687830396154c01f23c5a7d523cecd8dad03";

/// `BashCommandRegistryOption`: the option's spellings and whether it takes a value (`1`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BashCommandRegistryOption {
    pub names: Vec<String>,
    pub takes_value: bool,
}

/// `BashCommandRegistryNode`: the spellings, the options, the argument flags (bit 1: the
/// argument is a command, bit 2: a module), the subcommands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BashCommandRegistryNode {
    pub names: Vec<String>,
    pub options: Vec<BashCommandRegistryOption>,
    pub flags: u32,
    pub children: Vec<BashCommandRegistryNode>,
}

/// The registry as JSON (`BASH_COMMAND_REGISTRY`).
const BASH_COMMAND_REGISTRY_JSON: &str = include_str!("bash_command_registry.json");

/// One top-level entry: where its value lies in the JSON text, and the node once parsed.
struct RegistryEntry {
    span: (usize, usize),
    node: OnceLock<Option<BashCommandRegistryNode>>,
}

fn registry_index() -> &'static HashMap<String, RegistryEntry> {
    static INDEX: OnceLock<HashMap<String, RegistryEntry>> = OnceLock::new();
    INDEX.get_or_init(|| {
        index_registry(BASH_COMMAND_REGISTRY_JSON)
            .expect("the embedded registry is the original's table")
            .into_iter()
            .map(|(name, start, end)| {
                let entry = RegistryEntry {
                    span: (start, end),
                    node: OnceLock::new(),
                };
                (name, entry)
            })
            .collect()
    })
}

/// `Object.hasOwn(BASH_COMMAND_REGISTRY, name)`.
pub fn has_bash_command_registry_entry(name: &str) -> bool {
    registry_index().contains_key(name)
}

/// The number of executables in the registry.
pub fn bash_command_registry_len() -> usize {
    registry_index().len()
}

/// `BASH_COMMAND_REGISTRY[name]` (own keys only: `Object.hasOwn` in the original).
pub fn bash_command_registry_node(name: &str) -> Option<&'static BashCommandRegistryNode> {
    let entry = registry_index().get(name)?;
    entry
        .node
        .get_or_init(|| {
            let (start, end) = entry.span;
            let value: Value =
                serde_json::from_str(&BASH_COMMAND_REGISTRY_JSON[start..end]).ok()?;
            parse_node(&value).ok()
        })
        .as_ref()
}

/// The top-level entries of a registry JSON text: (name, value start, value end), in text
/// order (a repeated key: the later entry wins, as in the parsed object).
fn index_registry(json: &str) -> Result<Vec<(String, usize, usize)>, String> {
    let bytes = json.as_bytes();
    let skip = |mut at: usize| {
        while bytes.get(at).is_some_and(u8::is_ascii_whitespace) {
            at += 1;
        }
        at
    };
    let mut at = skip(0);
    if bytes.get(at) != Some(&b'{') {
        return Err("the registry is not an object".to_string());
    }
    let mut entries = Vec::new();
    at = skip(at + 1);
    if bytes.get(at) == Some(&b'}') {
        return Ok(entries);
    }
    loop {
        let key_end = end_of_value(bytes, at)?;
        let raw_key = &json[at..key_end];
        let key: String = serde_json::from_str(raw_key).map_err(|error| error.to_string())?;
        at = skip(key_end);
        if bytes.get(at) != Some(&b':') {
            return Err("a key is not followed by a colon".to_string());
        }
        let start = skip(at + 1);
        let end = end_of_value(bytes, start)?;
        entries.push((key, start, end));
        at = skip(end);
        match bytes.get(at) {
            Some(b',') => at = skip(at + 1),
            Some(b'}') => return Ok(entries),
            _ => return Err("an entry is not followed by a comma or the end".to_string()),
        }
    }
}

/// The end of the JSON value (string, array, object or scalar) that starts at `start`.
fn end_of_value(bytes: &[u8], start: usize) -> Result<usize, String> {
    let truncated = || "the registry text ends inside a value".to_string();
    let mut at = start;
    let mut depth = 0usize;
    loop {
        match *bytes.get(at).ok_or_else(truncated)? {
            b'"' => {
                at += 1;
                loop {
                    match *bytes.get(at).ok_or_else(truncated)? {
                        b'\\' => at += 2,
                        b'"' => break,
                        _ => at += 1,
                    }
                }
            }
            b'[' | b'{' => depth += 1,
            b']' | b'}' if depth > 0 => depth -= 1,
            b',' | b']' | b'}' if depth == 0 => return Ok(at),
            byte if depth == 0 && byte.is_ascii_whitespace() => return Ok(at),
            _ => {}
        }
        at += 1;
        if depth == 0 && matches!(bytes.get(start), Some(b'"' | b'[' | b'{')) {
            return Ok(at);
        }
    }
}

/// The registry from its JSON text: `{ name: [names, options, flags, children] }`.
pub fn parse_bash_command_registry(
    json: &str,
) -> Result<HashMap<String, BashCommandRegistryNode>, String> {
    let value: Value = serde_json::from_str(json).map_err(|error| error.to_string())?;
    let Value::Object(entries) = value else {
        return Err("the registry is not an object".to_string());
    };
    entries
        .into_iter()
        .map(|(name, node)| Ok((name, parse_node(&node)?)))
        .collect()
}

fn strings(value: &Value) -> Result<Vec<String>, String> {
    value
        .as_array()
        .ok_or("a name list is not an array")?
        .iter()
        .map(|name| {
            name.as_str()
                .map(str::to_string)
                .ok_or_else(|| "a name is not a string".to_string())
        })
        .collect()
}

fn parse_node(value: &Value) -> Result<BashCommandRegistryNode, String> {
    let parts = value.as_array().ok_or("a node is not an array")?;
    let [names, options, flags, children] = parts.as_slice() else {
        return Err("a node does not have four fields".to_string());
    };
    let options = options
        .as_array()
        .ok_or("the options are not an array")?
        .iter()
        .map(|option| {
            let pair = option.as_array().ok_or("an option is not an array")?;
            let [names, takes_value] = pair.as_slice() else {
                return Err("an option does not have two fields".to_string());
            };
            Ok(BashCommandRegistryOption {
                names: strings(names)?,
                takes_value: takes_value.as_u64() == Some(1),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let children = children
        .as_array()
        .ok_or("the children are not an array")?
        .iter()
        .map(parse_node)
        .collect::<Result<Vec<_>, String>>()?;
    Ok(BashCommandRegistryNode {
        names: strings(names)?,
        options,
        flags: flags.as_u64().ok_or("the flags are not a number")? as u32,
        children,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_registry_shape_parses() {
        // The first and last entries of the original's table, as it prints them.
        let json = r#"{"-":[["-"],[],1,[]],"zoxide":[["zoxide"],[],0,[[["query"],[[["--all"],0],[["--exclude"],1]],8,[]]]]}"#;
        let registry = parse_bash_command_registry(json).expect("the sample parses");
        assert_eq!(registry["-"].flags, 1);
        let query = &registry["zoxide"].children[0];
        assert_eq!(query.names, ["query"]);
        assert!(query.options[1].takes_value && !query.options[0].takes_value);
        assert!(parse_bash_command_registry("[]").is_err());
    }

    /// The lazy index answers as the full parse for every entry; the timings of both are
    /// printed (`./x test -p zc-core --release --lib embedded_registry -- --nocapture`).
    #[test]
    fn the_embedded_registry_is_the_originals_table() {
        let micros = |started: std::time::Instant| started.elapsed().as_micros();
        let started = std::time::Instant::now();
        let full = parse_bash_command_registry(BASH_COMMAND_REGISTRY_JSON)
            .expect("the embedded registry parses");
        let full_parse = micros(started);
        let started = std::time::Instant::now();
        let index = index_registry(BASH_COMMAND_REGISTRY_JSON).expect("the registry indexes");
        let index_scan = micros(started);
        let started = std::time::Instant::now();
        let git = bash_command_registry_node("git").expect("git is registered");
        let first_lookup = micros(started);
        eprintln!(
            "registry: full parse {full_parse} us, index scan {index_scan} us, \
             first lookup of git (index + node) {first_lookup} us"
        );
        // Coordinator's count of the extracted table (jq): 707 top-level commands.
        assert_eq!(
            (full.len(), index.len(), bash_command_registry_len()),
            (707, 707, 707)
        );
        assert_eq!(&full["git"], git);
        for (name, node) in &full {
            assert_eq!(bash_command_registry_node(name), Some(node), "{name}");
        }
        assert_eq!(full["-"].flags, 1);
        assert!(has_bash_command_registry_entry("zoxide"));
        assert!(!has_bash_command_registry_entry("toString"));
        assert_eq!(index_registry("{}"), Ok(Vec::new()));
        assert!(index_registry(r#"{"a":[1,"x\"y",{"b":[]}] "c":1}"#).is_err());
    }
}
