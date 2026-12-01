//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/generated/bash-command-registry.ts`:
//! the command registry generated from `@withfig/autocomplete` 2.692.3 (subcommands and options
//! of about 1,900 executables), used to find a stable command prefix for permission rules.
//!
//! NOT EMBEDDED YET: the data. The original's table is one line of 1.9 MB; it belongs in a JSON
//! file beside this module, read with `include_str!`, which lane t2 cannot create (the file is
//! outside its list; REQUESTS.md R7 gives the extraction command). Until then
//! `bash_command_registry_node` finds no executable: the permission policy then derives a stable
//! prefix only from its own overrides (`python -m`, `npm run`, `make`, `docker compose`, cloud
//! CLIs), and saved prefix rules of other executables match the raw command only. The parser
//! of the registry's JSON shape is complete and tested on a sample in the tests.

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

/// The registry as JSON (`BASH_COMMAND_REGISTRY`); empty until the data file exists (see the
/// module text).
const BASH_COMMAND_REGISTRY_JSON: &str = "{}";

/// `BASH_COMMAND_REGISTRY[name]`.
pub fn bash_command_registry_node(name: &str) -> Option<&'static BashCommandRegistryNode> {
    static REGISTRY: OnceLock<HashMap<String, BashCommandRegistryNode>> = OnceLock::new();
    REGISTRY
        .get_or_init(|| parse_bash_command_registry(BASH_COMMAND_REGISTRY_JSON).unwrap_or_default())
        .get(name)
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
        assert!(bash_command_registry_node("git").is_none());
    }
}
