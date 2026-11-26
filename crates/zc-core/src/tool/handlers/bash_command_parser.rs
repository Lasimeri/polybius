//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-command-parser.ts`: what a Bash
//! command consists of, as far as a decision about it may rely on.
//!
//! NOT YET PORTED: the shell parser (the `unbash` package the original calls). Until it is,
//! every command that is not blank is reported as unparseable (`has_parse_errors`). That is the
//! answer the original gives for a command its parser rejects, and every caller reads it as
//! "nothing is known": the command needs approval, its exit status gets no special reading, it
//! is not counted as silent.

use zc_json::number::is_js_whitespace;

use super::guarded::word::CommandWord;

/// What stands between a command and the one before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BashCommandOperator {
    /// `&&`
    And,
    /// `||`
    Or,
    /// `|`
    Pipe,
    /// `|&`
    PipeAnd,
    /// `;` or a new line.
    Sequence,
}

impl BashCommandOperator {
    /// The operator as the original names it.
    pub fn as_str(self) -> &'static str {
        match self {
            BashCommandOperator::And => "&&",
            BashCommandOperator::Or => "||",
            BashCommandOperator::Pipe => "|",
            BashCommandOperator::PipeAnd => "|&",
            BashCommandOperator::Sequence => "sequence",
        }
    }
}

/// A `NAME=value` in front of a command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BashCommandEnvAssignment {
    /// The variable.
    pub name: Option<String>,
    /// Its value.
    pub value: Option<String>,
}

/// A redirection of a command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BashCommandRedirect {
    /// The file descriptor written before the operator.
    pub file_descriptor: Option<i64>,
    /// The operator (`>`, `>>`, `<`, `2>&1`, ...).
    pub operator: String,
    /// The target word, or the body of a here-document.
    pub target: String,
}

/// One simple command of a command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BashCommandInvocation {
    /// The words with their positions.
    pub words: Vec<CommandWord>,
    /// The words as values.
    pub argv: Vec<String>,
    /// The text of the command.
    pub command_text: String,
    /// The assignments in front of it.
    pub env_assignments: Vec<BashCommandEnvAssignment>,
    /// It has such assignments.
    pub has_assignment_prefix: bool,
    /// One of its words is computed by the shell.
    pub has_dynamic_words: bool,
    /// It has redirections.
    pub has_redirects: bool,
    /// The command name.
    pub name: String,
    /// What stands between it and the command before it.
    pub operator_before: Option<BashCommandOperator>,
    /// Its redirections.
    pub redirects: Vec<BashCommandRedirect>,
}

/// The reading of a command line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BashCommandAnalysis {
    /// The simple commands in order.
    pub commands: Vec<BashCommandInvocation>,
    /// A word is computed by the shell.
    pub has_dynamic_words: bool,
    /// The line did not parse.
    pub has_parse_errors: bool,
    /// The line redirects.
    pub has_redirects: bool,
    /// The line uses syntax beyond simple commands, pipelines and lists.
    pub has_unsupported_syntax: bool,
    /// The kinds of that syntax.
    pub unsupported_node_types: Vec<String>,
}

/// Reads a command line. See the module text: without the parser, a command that is not blank
/// is unparseable.
pub fn analyze_bash_command(command: &str) -> BashCommandAnalysis {
    if command.trim_matches(is_js_whitespace).is_empty() {
        return BashCommandAnalysis::default();
    }
    BashCommandAnalysis {
        has_parse_errors: true,
        ..BashCommandAnalysis::default()
    }
}

/// A permission decision may rely on the analysis.
pub fn is_bash_command_permission_safe(analysis: &BashCommandAnalysis) -> bool {
    !analysis.has_parse_errors && !analysis.has_unsupported_syntax && !analysis.has_dynamic_words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blank_command_is_empty_and_any_other_is_unparseable_for_now() {
        assert_eq!(analyze_bash_command("  \n"), BashCommandAnalysis::default());
        assert!(is_bash_command_permission_safe(&analyze_bash_command("")));
        let analysis = analyze_bash_command("ls -la");
        assert!(analysis.has_parse_errors && analysis.commands.is_empty());
        assert!(!is_bash_command_permission_safe(&analysis));
        assert_eq!(BashCommandOperator::PipeAnd.as_str(), "|&");
    }
}
