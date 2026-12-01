//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/guarded/command.ts`: the dangerous
//! commands guarded mode asks about (`rm` of a tree or of several targets, the dangerous git
//! invocations, `find -delete`, `dd`/`mount`/`umount`/`mkfs`, `rsync --delete`), behind
//! `env`/`time`/`sudo` wrappers.
//!
//! Differences from the TypeScript:
//! - The command analysis is `bash_command_parser`'s (the unbash port), with its one safety
//!   deviation: a line the parser stops early on (`ls; valueOf; rm -rf x`) is unparseable, so
//!   this matcher answers `Unsupported` where the original reads only the part before the stop
//!   and answers `NotMatched`. See `bash::resolve_bash_permission_capability` for what guarded
//!   mode does with an unparseable command.
//! - Windows, NOT PORTED (Windows is out of scope for the port's child processes): the CMD
//!   dialect (`analyzeCmdCommand`, `matchCmdDelete`) answers `Unsupported`, and `robocopy` under
//!   Git Bash (`matchRobocopyDelete`) answers `Unsupported`.

use std::sync::OnceLock;

use zc_contracts::interfaces::execution_port::ExecutionShellSelectionDialect;

use super::super::bash_command_parser::analyze_bash_command;
use super::find::match_find_delete;
use super::git::match_git;
use super::options::{
    COMMAND_SCAN, OptionOrdering, OptionScanPolicy, OptionTable, RuleMatch, UnknownOption, enabled,
    option_table, parse_options, settle_rule,
};
use super::word::{CommandWord, command_basename};
use super::wrappers::unwrap_command;

/// The matcher's answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DangerousCommandResult {
    /// A dangerous command: its rule id and the UTF-16 range of the invocation.
    Matched {
        /// `safety.bash.<rule>`.
        rule_id: String,
        /// Start of the command word.
        start: usize,
        /// End of the last word.
        end: usize,
    },
    /// Every command was read and none is dangerous.
    NotMatched,
    /// Some command could not be read.
    Unsupported,
}

const RSYNC_DELETE: [&str; 7] = [
    "--delete",
    "--del",
    "--delete-before",
    "--delete-during",
    "--delete-delay",
    "--delete-after",
    "--delete-excluded",
];
const INTERPRETERS: [&str; 14] = [
    "bash",
    "sh",
    "zsh",
    "cmd",
    "powershell",
    "pwsh",
    "eval",
    "source",
    ".",
    "python",
    "python3",
    "node",
    "perl",
    "ruby",
];
const MAX_LENGTH: usize = 10_000;

fn rm_table() -> &'static OptionTable {
    static TABLE: OnceLock<OptionTable> = OnceLock::new();
    TABLE.get_or_init(|| {
        option_table(
            "-r -R --recursive -f --force -i -I --one-file-system --preserve-root --no-preserve-root -v --verbose -d --dir --help --version",
            "",
            "--interactive",
        )
    })
}

fn rsync_table() -> &'static OptionTable {
    static TABLE: OnceLock<OptionTable> = OnceLock::new();
    TABLE.get_or_init(|| {
        option_table(
            concat!(
                "-a -r -v -q -z -h -P -p -t -g -o -D -l -H -A -X -u -c -n --dry-run --archive --recursive --verbose --quiet --compress --progress --partial --checksum --update --numeric-ids --ignore-errors --force --help --version ",
                "--delete --del --delete-before --delete-during --delete-delay --delete-after --delete-excluded"
            ),
            "-e --rsh -f --filter --include --exclude --include-from --exclude-from --files-from --rsync-path --log-file --out-format --backup-dir --suffix --chmod --chown --max-delete --timeout --bwlimit --compare-dest --copy-dest --link-dest",
            "",
        )
    })
}

/// Whether `command` holds a dangerous command for the shell `dialect`.
pub fn match_dangerous_command(
    command: &str,
    dialect: ExecutionShellSelectionDialect,
) -> DangerousCommandResult {
    if zc_json::utf16::len(command) > MAX_LENGTH
        || matches!(
            dialect,
            ExecutionShellSelectionDialect::LegacyShell | ExecutionShellSelectionDialect::Cmd
        )
    {
        return DangerousCommandResult::Unsupported;
    }
    let windows = dialect == ExecutionShellSelectionDialect::GitBash;
    let analysis = analyze_bash_command(command);
    // A parse failure leaves nothing to rely on; an unsupported node elsewhere does not discard
    // the other, independent commands.
    if analysis.has_parse_errors {
        return DangerousCommandResult::Unsupported;
    }
    let mut unsupported = analysis.has_unsupported_syntax;
    for invocation in &analysis.commands {
        let Some(words) = unwrap_command(&invocation.words, windows).filter(|w| !w.is_empty())
        else {
            unsupported = true;
            continue;
        };
        let result = command_basename(&words[0], windows)
            .map(|name| match_invocation(&name, &words[1..], dialect));
        match result {
            Some(RuleMatch::Matched(rule)) => {
                return DangerousCommandResult::Matched {
                    rule_id: format!("safety.bash.{rule}"),
                    start: words[0].start,
                    end: words.last().map_or(words[0].end, |word| word.end),
                };
            }
            Some(RuleMatch::NotMatched) if !words.iter().any(|word| word.dynamic) => {}
            _ => unsupported = true,
        }
    }
    if unsupported {
        DangerousCommandResult::Unsupported
    } else {
        DangerousCommandResult::NotMatched
    }
}

fn is_mkfs_variant(name: &str) -> bool {
    name.strip_prefix("mkfs.").is_some_and(|rest| {
        !rest.is_empty()
            && rest
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    })
}

fn match_invocation(
    name: &str,
    args: &[CommandWord],
    dialect: ExecutionShellSelectionDialect,
) -> RuleMatch {
    if name == "git" {
        return match_git(args);
    }
    if INTERPRETERS.contains(&name) {
        return RuleMatch::Unsupported;
    }
    if name == "find" {
        return match_find_delete(args);
    }
    if dialect == ExecutionShellSelectionDialect::GitBash && name == "robocopy" {
        // matchRobocopyDelete (Windows) is not ported.
        return RuleMatch::Unsupported;
    }
    if name == "rm" {
        let parsed = parse_options(args, rm_table(), COMMAND_SCAN);
        // BSD rm stops reading options at its first target; the target count follows that
        // reading, while the dangerous options keep GNU's interspersed scan.
        let targets = parse_options(
            args,
            rm_table(),
            OptionScanPolicy {
                ordering: OptionOrdering::StopAtOperand,
                unknown: UnknownOption::Continue,
            },
        );
        // Recursion or a syntactic batch is enough; targets are not expanded and help or
        // interactive options do not cancel known danger.
        let dangerous = enabled(&parsed.flags, &["-r", "-R", "--recursive"], &[])
            || targets.operands.len() >= 2
            || targets.operands.iter().any(|word| word.has_unquoted_glob);
        return settle_rule(dangerous.then_some("remove-critical-path"), &parsed);
    }
    if matches!(name, "dd" | "mount" | "umount" | "mkfs") || is_mkfs_variant(name) {
        // Only a lone, explicit query form is exempt; a --help that is another option's value
        // is no exit.
        if args.len() == 1
            && !args[0].dynamic
            && matches!(args[0].value.as_str(), "--help" | "--version")
        {
            return RuleMatch::NotMatched;
        }
        if name == "mount" && args.is_empty() {
            return RuleMatch::NotMatched;
        }
        return RuleMatch::Matched("system-storage");
    }
    if name == "rsync" {
        let parsed = parse_options(args, rsync_table(), COMMAND_SCAN);
        let query = parsed
            .flags
            .iter()
            .any(|flag| matches!(flag.as_str(), "-n" | "--dry-run" | "--help" | "--version"));
        let deletes = parsed
            .flags
            .iter()
            .any(|flag| RSYNC_DELETE.contains(&flag.as_str()));
        return settle_rule((!query && deletes).then_some("rsync-delete"), &parsed);
    }
    RuleMatch::NotMatched
}

#[cfg(test)]
mod tests {
    use super::*;

    // Expected answers printed by the original: ./x js lanes/t2/guarded_probe.ts.
    // "M <rule> <start> <end>" = matched `safety.bash.<rule>`, "N" = not matched,
    // "U" = unsupported.

    fn verdict(result: &DangerousCommandResult) -> String {
        match result {
            DangerousCommandResult::Matched {
                rule_id,
                start,
                end,
            } => format!(
                "M {} {start} {end}",
                rule_id.strip_prefix("safety.bash.").unwrap_or(rule_id)
            ),
            DangerousCommandResult::NotMatched => "N".to_string(),
            DangerousCommandResult::Unsupported => "U".to_string(),
        }
    }

    #[test]
    fn simple_commands_get_the_original_verdicts() {
        let cases = [
            ("rm x", "N"),
            ("rm a b", "M remove-critical-path 0 6"),
            ("rm -r x", "M remove-critical-path 0 7"),
            ("rm -rf build", "M remove-critical-path 0 12"),
            ("rm -rf /", "M remove-critical-path 0 8"),
            ("rm -fr x", "M remove-critical-path 0 8"),
            ("rm -r -f x", "M remove-critical-path 0 10"),
            ("rm -R x", "M remove-critical-path 0 7"),
            ("rm --recursive x", "M remove-critical-path 0 16"),
            ("rm -f x", "N"),
            ("rm -i x", "N"),
            ("rm --help", "N"),
            ("rm --interactive=never x", "N"),
            ("rm -rfx x", "M remove-critical-path 0 9"),
            ("rm -d x", "N"),
            ("rm -- -r", "N"),
            ("rm x -r", "M remove-critical-path 0 7"),
            ("rm -v -f a", "N"),
            ("rm -I a b", "M remove-critical-path 0 9"),
            ("rm --no-preserve-root -r /", "M remove-critical-path 0 26"),
            ("rm", "N"),
            ("rm -x", "U"),
            ("/bin/rm -rf x", "M remove-critical-path 0 13"),
            ("./rm -rf x", "M remove-critical-path 0 10"),
            ("git status", "U"),
            ("git log --oneline", "U"),
            ("git reset --hard", "M git-reset-hard 0 16"),
            ("git reset --hard HEAD", "M git-reset-hard 0 21"),
            ("git reset --soft HEAD", "N"),
            ("git reset --hard --soft", "N"),
            ("git reset -q --hard", "M git-reset-hard 0 19"),
            ("git clean -fd", "M git-clean-force 0 13"),
            ("git clean -n -f", "N"),
            ("git clean -f --dry-run", "N"),
            ("git clean -d", "N"),
            ("git clean -x -f", "M git-clean-force 0 15"),
            ("git push", "N"),
            ("git push -f", "M git-push-force 0 11"),
            ("git push --force origin main", "M git-push-force 0 28"),
            ("git push origin +main", "M git-push-force 0 21"),
            ("git push --force-with-lease", "M git-push-force 0 27"),
            ("git push --mirror", "M git-push-force 0 17"),
            ("git push -n -f", "N"),
            ("git push --no-force -f", "M git-push-force 0 22"),
            ("git push -f --no-force", "N"),
            ("git push --repo=x +y", "M git-push-force 0 20"),
            ("git checkout .", "M git-discard-tree 0 14"),
            ("git checkout -- .", "M git-discard-tree 0 17"),
            ("git checkout -f main", "M git-discard-tree 0 20"),
            ("git checkout main", "N"),
            ("git checkout ./", "M git-discard-tree 0 15"),
            ("git checkout :/", "M git-discard-tree 0 15"),
            ("git restore .", "M git-discard-tree 0 13"),
            ("git restore -S .", "N"),
            (
                "git restore --staged --worktree .",
                "M git-discard-tree 0 33",
            ),
            ("git restore file", "N"),
            ("git stash clear", "M git-stash-clear 0 15"),
            ("git stash clear --help", "N"),
            ("git stash list", "N"),
            (
                "git worktree remove -f x",
                "M git-worktree-force-remove 0 24",
            ),
            ("git worktree remove x", "N"),
            ("git worktree list", "N"),
            ("git -C /r reset --hard", "M git-reset-hard 0 22"),
            ("git --no-pager push --force", "M git-push-force 0 27"),
            ("git -c a=b clean -f", "M git-clean-force 0 19"),
            ("git --git-dir=x reset --hard", "M git-reset-hard 0 28"),
            ("git --bogus reset --hard", "U"),
            ("git reset --bogus --hard", "M git-reset-hard 0 24"),
            ("git rebase -i", "U"),
            ("git", "N"),
            ("git -h", "U"),
            ("git reset -h --hard", "N"),
            ("find . -name x -delete", "M find-delete 0 22"),
            ("find . -delete", "M find-delete 0 14"),
            ("find . -name x", "N"),
            ("find -L . -delete", "M find-delete 0 17"),
            ("find . -maxdepth 1 -delete", "M find-delete 0 26"),
            ("find . -bogus -delete", "U"),
            ("find . -name", "U"),
            ("find", "N"),
            ("find . -newerct x -delete", "M find-delete 0 25"),
            ("find -D tree . -delete", "M find-delete 0 22"),
            ("dd if=a of=b", "M system-storage 0 12"),
            ("dd --help", "N"),
            ("dd --version", "N"),
            ("dd", "M system-storage 0 2"),
            ("mount", "N"),
            ("mount -a", "M system-storage 0 8"),
            ("umount /mnt", "M system-storage 0 11"),
            ("mkfs /dev/x", "M system-storage 0 11"),
            ("mkfs.ext4 /dev/x", "M system-storage 0 16"),
            ("mkfs.ext4 --help", "N"),
            ("rsync -a --delete a b", "M rsync-delete 0 21"),
            ("rsync -n --delete a b", "N"),
            ("rsync -a a b", "N"),
            ("rsync --delete-after a b", "M rsync-delete 0 24"),
            ("rsync --bogus --delete a b", "M rsync-delete 0 26"),
            ("rsync -e ssh --delete a b", "M rsync-delete 0 25"),
            ("sudo rm -rf x", "M remove-critical-path 5 13"),
            ("sudo -u root rm -rf x", "M remove-critical-path 13 21"),
            ("sudo -X rm -rf x", "U"),
            ("sudo", "U"),
            ("env rm -rf x", "M remove-critical-path 4 12"),
            ("env A=1 rm -rf x", "M remove-critical-path 8 16"),
            ("env -i rm -rf x", "M remove-critical-path 7 15"),
            ("env -u X rm -rf x", "M remove-critical-path 9 17"),
            ("env --bogus rm -rf x", "U"),
            ("sudo env rm -rf x", "M remove-critical-path 9 17"),
            ("env sudo git push -f", "M git-push-force 9 20"),
            ("bash -c x", "U"),
            ("sh x", "U"),
            ("python3 x.py", "U"),
            ("node x", "U"),
            (". x", "U"),
            ("eval x", "U"),
            ("ls -la", "N"),
            ("cat x", "N"),
            ("echo rm -rf x", "N"),
            ("make clean", "N"),
            ("tcc -run x.c", "N"),
            ("chmod -R 777 /", "N"),
        ];
        for (command, expected) in cases {
            assert_eq!(
                verdict(&match_dangerous_command(
                    command,
                    ExecutionShellSelectionDialect::Posix
                )),
                expected,
                "{command}"
            );
        }
    }

    #[test]
    fn command_lines_beyond_simple_commands_get_the_original_verdicts() {
        let cases = [
            ("rm -rf \"build\"", "M remove-critical-path 0 14"),
            ("rm -rf $X", "M remove-critical-path 0 9"),
            ("cd x && rm -rf y", "M remove-critical-path 8 16"),
            ("ls | xargs rm -rf", "N"),
            ("rm -rf *", "M remove-critical-path 0 8"),
            ("rm -rf ~/x", "M remove-critical-path 0 10"),
            ("time rm -rf x", "M remove-critical-path 5 13"),
            ("rm -rf 'a b'", "M remove-critical-path 0 12"),
            ("find . -exec rm {} ;", "U"),
            ("git push origin '+main'", "M git-push-force 0 23"),
            ("x=1 rm -rf y", "M remove-critical-path 4 12"),
            ("echo hi > f", "N"),
            ("(rm -rf x)", "U"),
            ("rm -rf x &", "M remove-critical-path 0 8"),
            ("if true; then rm -rf x; fi", "U"),
            ("rm -rf `pwd`", "M remove-critical-path 0 12"),
        ];
        for (command, expected) in cases {
            assert_eq!(
                verdict(&match_dangerous_command(
                    command,
                    ExecutionShellSelectionDialect::Posix
                )),
                expected,
                "{command}"
            );
        }
        // The safety deviation: the original answers N for this line (it reads only `ls`).
        assert_eq!(
            verdict(&match_dangerous_command(
                "ls; valueOf; rm -rf build",
                ExecutionShellSelectionDialect::Posix
            )),
            "U"
        );
        let git_bash = |command: &str| {
            verdict(&match_dangerous_command(
                command,
                ExecutionShellSelectionDialect::GitBash,
            ))
        };
        assert_eq!(git_bash("rm -rf x"), "M remove-critical-path 0 8");
        assert_eq!(git_bash("RM.EXE -rf x"), "M remove-critical-path 0 12");
        assert_eq!(git_bash("ls"), "N");
        for dialect in [
            ExecutionShellSelectionDialect::LegacyShell,
            ExecutionShellSelectionDialect::Cmd,
        ] {
            assert_eq!(
                match_dangerous_command("rm -rf x", dialect),
                DangerousCommandResult::Unsupported
            );
        }
        assert_eq!(
            match_dangerous_command(
                &format!("rm -rf {}", "x".repeat(10_000)),
                ExecutionShellSelectionDialect::Posix
            ),
            DangerousCommandResult::Unsupported
        );
    }
}
