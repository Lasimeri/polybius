//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/guarded/git.ts`: the dangerous git
//! invocations of the guarded matcher (hard reset, forced clean, forced push, discarding the
//! working tree, clearing the stash, force-removing a worktree).

use std::sync::OnceLock;

use super::options::{
    COMMAND_SCAN, OptionTable, ParsedOptions, RuleMatch, WRAPPER_SCAN, enabled, option_table,
    parse_options, settle_rule,
};
use super::word::CommandWord;

// Leading options abort on anything unknown, so the common ones (-c, -p, -P, --exec-path) must
// be known; `-c` only skips its value and its configuration is not interpreted.
fn front() -> &'static OptionTable {
    static TABLE: OnceLock<OptionTable> = OnceLock::new();
    TABLE.get_or_init(|| {
        option_table(
            "--no-pager -P --paginate -p --literal-pathspecs --glob-pathspecs --noglob-pathspecs --icase-pathspecs --bare --no-replace-objects --no-optional-locks",
            "-C --git-dir --work-tree --namespace -c --config-env --super-prefix",
            "--exec-path",
        )
    })
}

macro_rules! common {
    ($rest:literal) => {
        concat!("-h --help -q --quiet -v --verbose ", $rest)
    };
}

fn subcommand_table(name: &str) -> Option<&'static OptionTable> {
    static RESET: OnceLock<OptionTable> = OnceLock::new();
    static CLEAN: OnceLock<OptionTable> = OnceLock::new();
    static PUSH: OnceLock<OptionTable> = OnceLock::new();
    static CHECKOUT: OnceLock<OptionTable> = OnceLock::new();
    static RESTORE: OnceLock<OptionTable> = OnceLock::new();
    match name {
        "reset" => Some(RESET.get_or_init(|| {
            option_table(
                common!("--hard --soft --mixed --merge --keep -p --patch -N --intent-to-add --no-refresh --refresh --recurse-submodules --no-recurse-submodules"),
                "",
                "",
            )
        })),
        "clean" => Some(CLEAN.get_or_init(|| {
            option_table(
                common!("-f --force -d -x -X -n --dry-run --no-dry-run -i --interactive"),
                "-e --exclude",
                "",
            )
        })),
        "push" => Some(PUSH.get_or_init(|| {
            option_table(
                common!("-f --force --no-force --mirror --no-mirror -n --dry-run --no-dry-run --no-force-with-lease --force-if-includes --no-force-if-includes --all --branches --tags --delete -d --prune --atomic --no-atomic --porcelain --follow-tags --no-follow-tags --set-upstream -u --thin --no-thin --progress --no-progress --ipv4 -4 --ipv6 -6"),
                "--repo --receive-pack --exec -o --push-option",
                "--force-with-lease --signed --recurse-submodules",
            )
        })),
        "checkout" => Some(CHECKOUT.get_or_init(|| {
            option_table(
                common!("-f --force --no-force --detach --ours --theirs -m --merge --conflict -p --patch --ignore-other-worktrees --recurse-submodules --no-recurse-submodules --no-overlay --overlay"),
                "-b -B --orphan --conflict",
                "",
            )
        })),
        "restore" => Some(RESTORE.get_or_init(|| {
            option_table(
                common!("-W --worktree --no-worktree -S --staged --no-staged --ours --theirs -m --merge -p --patch --ignore-unmerged --overlay --no-overlay --recurse-submodules --no-recurse-submodules"),
                "-s --source --conflict",
                "",
            )
        })),
        _ => None,
    }
}

const FORCE: [&str; 2] = ["-f", "--force"];
const TREE: [&str; 3] = [".", "./", ":/"];

fn is_tree(word: &CommandWord) -> bool {
    !word.dynamic && TREE.contains(&word.value.as_str())
}

fn has_help(flags: &[String]) -> bool {
    flags.iter().any(|flag| flag == "--help" || flag == "-h")
}

/// The git rule of `git <words>`: matched, a supported miss, or beyond the grammar.
pub fn match_git(words: &[CommandWord]) -> RuleMatch {
    let front = parse_options(words, front(), WRAPPER_SCAN);
    if front.unsupported || front.operands.first().is_some_and(|word| word.dynamic) {
        return RuleMatch::Unsupported;
    }
    let Some((head, args)) = front.operands.split_first() else {
        return RuleMatch::NotMatched;
    };
    let table = match head.value.as_str() {
        "stash" => {
            if args.first().is_some_and(|word| word.dynamic) {
                return RuleMatch::Unsupported;
            }
            if args.first().map(|word| word.value.as_str()) != Some("clear") {
                return RuleMatch::NotMatched;
            }
            static HELP: OnceLock<OptionTable> = OnceLock::new();
            let help = HELP.get_or_init(|| option_table("-h --help", "", ""));
            let parsed = parse_options(&args[1..], help, COMMAND_SCAN);
            return settle_rule(
                (!has_help(&parsed.flags)).then_some("git-stash-clear"),
                &parsed,
            );
        }
        "worktree" => {
            if args.first().is_some_and(|word| word.dynamic) {
                return RuleMatch::Unsupported;
            }
            if args.first().map(|word| word.value.as_str()) != Some("remove") {
                return RuleMatch::NotMatched;
            }
            static REMOVE: OnceLock<OptionTable> = OnceLock::new();
            let remove =
                REMOVE.get_or_init(|| option_table("-h --help -f --force --no-force", "", ""));
            let parsed = parse_options(&args[1..], remove, COMMAND_SCAN);
            return settle_rule(
                (!has_help(&parsed.flags) && enabled(&parsed.flags, &FORCE, &["--no-force"]))
                    .then_some("git-worktree-force-remove"),
                &parsed,
            );
        }
        other => match subcommand_table(other) {
            Some(table) => table,
            None => return RuleMatch::Unsupported,
        },
    };
    let parsed = parse_options(args, table, COMMAND_SCAN);
    // Git's -h/--help is a reliable query exit; unknown options change nothing about that.
    if has_help(&parsed.flags) {
        return RuleMatch::NotMatched;
    }
    settle_rule(git_rule(&head.value, &parsed), &parsed)
}

fn git_rule(head: &str, parsed: &ParsedOptions) -> Option<&'static str> {
    let ParsedOptions {
        flags, operands, ..
    } = parsed;
    let dry_run = enabled(flags, &["-n", "--dry-run"], &["--no-dry-run"]);
    let force = enabled(flags, &FORCE, &["--no-force"]);
    match head {
        "reset" => enabled(
            flags,
            &["--hard"],
            &["--soft", "--mixed", "--merge", "--keep", "-p", "--patch"],
        )
        .then_some("git-reset-hard"),
        "clean" => (!dry_run && force).then_some("git-clean-force"),
        "push" => {
            let refspecs: &[CommandWord] = if flags.iter().any(|flag| flag == "--repo") {
                operands
            } else {
                operands.get(1..).unwrap_or(&[])
            };
            // A glob marks the whole word dynamic, but a known `+` prefix is still evidence of
            // a forced push.
            (!dry_run
                && (force
                    || enabled(flags, &["--force-with-lease"], &["--no-force-with-lease"])
                    || enabled(flags, &["--mirror"], &["--no-mirror"])
                    || refspecs.iter().any(|word| word.value.starts_with('+'))))
            .then_some("git-push-force")
        }
        "checkout" => (force || operands.iter().any(is_tree)).then_some("git-discard-tree"),
        "restore" => {
            let staged_only = enabled(flags, &["-S", "--staged"], &["--no-staged"])
                && !enabled(flags, &["-W", "--worktree"], &["--no-worktree"]);
            (!staged_only && operands.iter().any(is_tree)).then_some("git-discard-tree")
        }
        _ => None,
    }
}
