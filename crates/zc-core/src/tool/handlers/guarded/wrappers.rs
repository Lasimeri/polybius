//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/guarded/wrappers.ts`: the real
//! command behind `env`, `time` and `sudo`.

use std::sync::OnceLock;

use super::options::{OptionTable, WRAPPER_SCAN, option_table, parse_options};
use super::word::{CommandWord, command_basename};

fn wrapper_table(name: &str) -> Option<&'static OptionTable> {
    static ENV: OnceLock<OptionTable> = OnceLock::new();
    static TIME: OnceLock<OptionTable> = OnceLock::new();
    static SUDO: OnceLock<OptionTable> = OnceLock::new();
    match name {
        "env" => Some(ENV.get_or_init(|| {
            option_table("-i --ignore-environment -0 --null -v --debug", "-u --unset -C --chdir", "")
        })),
        "time" => Some(TIME.get_or_init(|| {
            option_table(
                "-a --append -p --portability -v --verbose -q --quiet",
                "-o --output -f --format",
                "",
            )
        })),
        "sudo" => Some(SUDO.get_or_init(|| {
            option_table(
                "-A --askpass -b --background -E --preserve-env -H --set-home -K --remove-timestamp -k --reset-timestamp -n --non-interactive -S --stdin",
                "-u --user -g --group -h --host -p --prompt -C --close-from -T --command-timeout -D --chdir -R --chroot",
                "",
            )
        })),
        _ => None,
    }
}

fn is_assignment(value: &str) -> bool {
    let Some(equals) = value.find('=') else {
        return false;
    };
    let name = &value[..equals];
    let mut characters = name.chars();
    characters
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && characters.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// The words of the real command, or `None` when a wrapper's options cannot be read (an
/// unknown option decides where the real command starts, so nothing can be guessed) or no
/// command is left.
pub fn unwrap_command(input: &[CommandWord], windows: bool) -> Option<Vec<CommandWord>> {
    let mut words: Vec<CommandWord> = input.to_vec();
    while !words.is_empty() {
        let name = command_basename(&words[0], windows)?;
        let Some(table) = wrapper_table(&name) else {
            return Some(words);
        };
        let parsed = parse_options(&words[1..], table, WRAPPER_SCAN);
        if parsed.unsupported {
            return None;
        }
        words = parsed.operands;
        if name == "env" || name == "sudo" {
            while words.first().is_some_and(|word| is_assignment(&word.value)) {
                words.remove(0);
            }
        }
    }
    None
}
