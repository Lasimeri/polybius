//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-command-parser.ts`: what a Bash
//! command consists of, as far as a decision about it may rely on. The shell parser is the port
//! of `unbash` 4.0.1 (`zc_libs::bash`).
//!
//! Differences from the original:
//! - SAFETY DEVIATION: when the parser stops before the end of the line (a token that cannot
//!   start or continue a command in command position: `fi`, `done`, `then`, `)`, `;;`, and the
//!   words `toString` / `valueOf`, which unbash finds on Object.prototype), the original reads
//!   only the commands before it and drops the rest without an error: `ls; valueOf; rm -rf build`
//!   is the single command `ls` there, judged read-only (no approval in build mode) and not
//!   dangerous (guarded mode runs it), while bash runs the `rm`. Here such a line is unparseable.
//!   Probe: lanes/t2/early_stop_probe.ts.
//! - The original's `analyzeBashCommand` throws (stack overflow) or never returns when it reads
//!   a word whose parts cannot be computed (`Word::unresolved`, for example an unterminated
//!   backtick ending in `>`), or when its parser loops (`$'...\`). Here the command is reported
//!   unparseable (`has_parse_errors`), which every caller reads as "nothing is known".
//! - A command nested deeper than `zc_libs::bash::parser::MAX_NESTING` levels is unparseable
//!   here; the original goes on until its stack runs out.

use zc_json::number::is_js_whitespace;
use zc_libs::bash::parser::parse;
use zc_libs::bash::types::{AndOr, Command, Node, Pipeline, Redirect, Statement, Word, WordPart};

use super::guarded::word::{CommandWord, literal_posix_word};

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

    fn from_parser(operator: &str) -> BashCommandOperator {
        match operator {
            "&&" => BashCommandOperator::And,
            "||" => BashCommandOperator::Or,
            "|&" => BashCommandOperator::PipeAnd,
            _ => BashCommandOperator::Pipe,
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
#[derive(Debug, Clone, PartialEq)]
pub struct BashCommandRedirect {
    /// The file descriptor written before the operator (a JavaScript number).
    pub file_descriptor: Option<f64>,
    /// The operator (`>`, `>>`, `<`, `<<`, `>&`, ...).
    pub operator: String,
    /// The target word, or the content of a here-document.
    pub target: String,
}

/// One simple command of a command line.
#[derive(Debug, Clone, PartialEq)]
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
#[derive(Debug, Clone, Default, PartialEq)]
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

const MAX_BASH_PARSE_LENGTH: usize = 10_000;
const SUPPORTED_CONTAINER_NODES: [&str; 3] = ["AndOr", "Pipeline", "Statement"];

/// Reads a command line (unparseable where the parser stopped early, see the module text).
pub fn analyze_bash_command(command: &str) -> BashCommandAnalysis {
    match analyze_bash_command_checked(command) {
        Ok(OriginalAnalysis {
            analysis,
            stopped_early: false,
        }) => analysis,
        _ => unparseable(),
    }
}

/// The original throws or never returns for this command (see the module text).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Unreadable;

/// The original's analysis, and whether its parser stopped before the end of the line.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct OriginalAnalysis {
    pub analysis: BashCommandAnalysis,
    pub stopped_early: bool,
}

/// `analyzeBashCommand` as the original answers, with `Err` where it throws or never returns.
pub(crate) fn analyze_bash_command_checked(command: &str) -> Result<OriginalAnalysis, Unreadable> {
    let whole = |analysis| OriginalAnalysis {
        analysis,
        stopped_early: false,
    };
    if command.trim_matches(is_js_whitespace).is_empty() {
        return Ok(whole(BashCommandAnalysis::default()));
    }
    if zc_json::utf16::len(command) > MAX_BASH_PARSE_LENGTH {
        return Ok(whole(unparseable()));
    }
    let Ok(script) = parse(command) else {
        return Err(Unreadable);
    };
    let mut collector = Collector {
        source: command.encode_utf16().collect(),
        commands: Vec::new(),
        has_dynamic_words: false,
        has_redirects: false,
        unsupported_node_types: Vec::new(),
        unreadable: false,
    };
    for (index, statement) in script.commands.iter().enumerate() {
        let operator_before = (index > 0).then_some(BashCommandOperator::Sequence);
        collector.statement(statement, operator_before, &[]);
    }
    if collector.unreadable {
        return Err(Unreadable);
    }
    let unsupported_node_types: Vec<String> = collector
        .unsupported_node_types
        .into_iter()
        .filter(|kind| !SUPPORTED_CONTAINER_NODES.contains(&kind.as_str()))
        .collect();
    Ok(OriginalAnalysis {
        analysis: BashCommandAnalysis {
            commands: collector.commands,
            has_dynamic_words: collector.has_dynamic_words,
            has_parse_errors: script
                .errors
                .as_ref()
                .is_some_and(|errors| !errors.is_empty()),
            has_redirects: collector.has_redirects,
            has_unsupported_syntax: !unsupported_node_types.is_empty(),
            unsupported_node_types,
        },
        stopped_early: script.unparsed_rest.is_some(),
    })
}

/// A permission decision may rely on the analysis.
pub fn is_bash_command_permission_safe(analysis: &BashCommandAnalysis) -> bool {
    !analysis.has_parse_errors && !analysis.has_unsupported_syntax && !analysis.has_dynamic_words
}

fn unparseable() -> BashCommandAnalysis {
    BashCommandAnalysis {
        has_parse_errors: true,
        ..BashCommandAnalysis::default()
    }
}

struct Collector {
    source: Vec<u16>,
    commands: Vec<BashCommandInvocation>,
    has_dynamic_words: bool,
    has_redirects: bool,
    /// In insertion order, without repeats (the original's `Set`).
    unsupported_node_types: Vec<String>,
    /// An unresolved word was read (the original throws there).
    unreadable: bool,
}

impl Collector {
    fn unsupported(&mut self, kind: &str) {
        if !self
            .unsupported_node_types
            .iter()
            .any(|known| known == kind)
        {
            self.unsupported_node_types.push(kind.to_string());
        }
    }

    fn slice(&self, start: usize, end: usize) -> String {
        let end = end.min(self.source.len());
        if start >= end {
            return String::new();
        }
        String::from_utf16_lossy(&self.source[start..end])
    }

    /// `wordValue`, noting an unresolved word.
    fn value(&mut self, word: &Word) -> String {
        if word.unresolved {
            self.unreadable = true;
        }
        word.value.clone()
    }

    /// `wordHasDynamicParts`: command and process substitutions, and every other expansion.
    fn dynamic(&mut self, word: &Word) -> bool {
        if word.unresolved {
            self.unreadable = true;
        }
        word.parts
            .as_ref()
            .is_some_and(|parts| parts.iter().any(part_has_dynamic_execution))
    }

    /// `redirectsHaveDynamicWords` (short-circuit as the original: a body after a dynamic
    /// target is not read).
    fn redirects_dynamic(&mut self, redirects: &[&Redirect]) -> bool {
        redirects.iter().any(|redirect| {
            redirect
                .target
                .as_ref()
                .is_some_and(|word| self.dynamic(word))
                || redirect
                    .body
                    .as_ref()
                    .is_some_and(|word| self.dynamic(word))
        })
    }

    fn statement(
        &mut self,
        statement: &Statement,
        operator_before: Option<BashCommandOperator>,
        outer: &[&Redirect],
    ) {
        if statement.background == Some(true) {
            self.unsupported("background");
        }
        if !statement.redirects.is_empty() {
            self.has_redirects = true;
            let own: Vec<&Redirect> = statement.redirects.iter().collect();
            if self.redirects_dynamic(&own) {
                self.has_dynamic_words = true;
            }
        }
        let mut redirects: Vec<&Redirect> = outer.to_vec();
        redirects.extend(statement.redirects.iter());
        self.node(&statement.command, operator_before, &redirects);
    }

    fn node(
        &mut self,
        node: &Node,
        operator_before: Option<BashCommandOperator>,
        redirects: &[&Redirect],
    ) {
        match node {
            Node::Command(command) => self.simple_command(command, operator_before, redirects),
            Node::AndOr(and_or) => self.and_or(and_or, operator_before, redirects),
            Node::Pipeline(pipeline) => self.pipeline(pipeline, operator_before, redirects),
            Node::Statement(statement) => self.statement(statement, operator_before, redirects),
            other => self.unsupported(other.type_name()),
        }
    }

    fn and_or(
        &mut self,
        node: &AndOr,
        operator_before: Option<BashCommandOperator>,
        redirects: &[&Redirect],
    ) {
        for (index, command) in node.commands.iter().enumerate() {
            let operator = if index == 0 {
                operator_before
            } else {
                node.operators
                    .get(index - 1)
                    .map(|op| BashCommandOperator::from_parser(op))
            };
            self.node(command, operator, redirects);
        }
    }

    fn pipeline(
        &mut self,
        node: &Pipeline,
        operator_before: Option<BashCommandOperator>,
        redirects: &[&Redirect],
    ) {
        let first_command_index = self.commands.len();
        for (index, command) in node.commands.iter().enumerate() {
            let operator = if index == 0 {
                operator_before
            } else {
                node.operators
                    .get(index - 1)
                    .map(|op| BashCommandOperator::from_parser(op))
            };
            self.node(command, operator, redirects);
        }
        // unbash lifts the `time` keyword out of argv into Pipeline.time; put the located wrapper
        // back as a word, or the arguments of `time -o file` would be taken for the executable.
        if node.time == Some(true) && first_command_index < self.commands.len() {
            let words_start = self.commands[first_command_index]
                .words
                .first()
                .map_or(self.source.len(), |word| word.start);
            let prefix: Vec<u16> = {
                let end = words_start.min(self.source.len());
                if node.pos < end {
                    self.source[node.pos..end].to_vec()
                } else {
                    Vec::new()
                }
            };
            if let Some(index) = find_time_word(&prefix) {
                self.commands[first_command_index].words.insert(
                    0,
                    CommandWord {
                        value: "time".to_string(),
                        dynamic: false,
                        has_unquoted_glob: false,
                        start: node.pos + index,
                        end: node.pos + index + 4,
                    },
                );
            }
        }
    }

    fn simple_command(
        &mut self,
        command: &Command,
        operator_before: Option<BashCommandOperator>,
        statement_redirects: &[&Redirect],
    ) {
        let mut redirects: Vec<&Redirect> = statement_redirects.to_vec();
        redirects.extend(command.redirects.iter());
        let words: Vec<&Word> = command.name.iter().chain(command.suffix.iter()).collect();
        let argv: Vec<String> = words.iter().map(|word| self.value(word)).collect();
        let env_assignments: Vec<BashCommandEnvAssignment> = command
            .prefix
            .iter()
            .map(|assignment| BashCommandEnvAssignment {
                name: assignment.name.clone(),
                value: assignment.value.as_ref().map(|value| self.value(value)),
            })
            .collect();
        let mut has_dynamic_words = false;
        for word in &words {
            if self.dynamic(word) {
                has_dynamic_words = true;
                break;
            }
        }
        if !has_dynamic_words {
            for assignment in &command.prefix {
                if let Some(value) = &assignment.value
                    && self.dynamic(value)
                {
                    has_dynamic_words = true;
                    break;
                }
            }
        }
        if !has_dynamic_words {
            has_dynamic_words = self.redirects_dynamic(&redirects);
        }
        if has_dynamic_words {
            self.has_dynamic_words = true;
        }
        if !redirects.is_empty() {
            self.has_redirects = true;
        }
        let name = match &command.name {
            Some(name) => self.value(name),
            None => String::new(),
        };
        let facts: Vec<CommandWord> = words
            .iter()
            .map(|word| {
                let mut fact = literal_posix_word(&word.text, word.pos, word.end);
                // Only the globs of top-level literal pieces: the payload of a variable, a
                // substitution or a brace is no evidence of a deletion target in the text.
                if let Some(parts) = &word.parts {
                    fact.has_unquoted_glob = parts.iter().any(|part| match part {
                        WordPart::Literal { text, .. } => {
                            literal_posix_word(text, 0, zc_json::utf16::len(text)).has_unquoted_glob
                        }
                        _ => false,
                    });
                }
                fact
            })
            .collect();
        let redirects: Vec<BashCommandRedirect> = redirects
            .iter()
            .map(|redirect| BashCommandRedirect {
                file_descriptor: redirect.file_descriptor,
                operator: redirect.operator.clone(),
                target: match &redirect.target {
                    Some(target) => self.value(target),
                    None => redirect.content.clone().unwrap_or_default(),
                },
            })
            .collect();
        self.commands.push(BashCommandInvocation {
            words: facts,
            argv,
            command_text: self.slice(command.pos, command.end),
            env_assignments,
            has_assignment_prefix: !command.prefix.is_empty(),
            has_dynamic_words,
            has_redirects: !redirects.is_empty(),
            name,
            operator_before,
            redirects,
        });
    }
}

/// `partHasDynamicExecution`: substitutions run before the command; every other expansion is
/// not a plain argv word either.
fn part_has_dynamic_execution(part: &WordPart) -> bool {
    match part {
        WordPart::AnsiCQuoted { .. } | WordPart::Literal { .. } | WordPart::SingleQuoted { .. } => {
            false
        }
        WordPart::DoubleQuoted { parts, .. } | WordPart::LocaleString { parts, .. } => {
            parts.iter().any(part_has_dynamic_execution)
        }
        WordPart::CommandExpansion { .. }
        | WordPart::ProcessSubstitution { .. }
        | WordPart::ArithmeticExpansion { .. }
        | WordPart::BraceExpansion { .. }
        | WordPart::ExtendedGlob { .. }
        | WordPart::ParameterExpansion(_)
        | WordPart::SimpleExpansion { .. } => true,
    }
}

/// `/\btime\b/.exec(prefix)?.index` (JavaScript word characters: ASCII letters, digits, `_`).
fn find_time_word(prefix: &[u16]) -> Option<usize> {
    let is_word = |unit: Option<&u16>| {
        unit.is_some_and(|&c| c < 128 && ((c as u8).is_ascii_alphanumeric() || c == b'_' as u16))
    };
    let needle: Vec<u16> = "time".encode_utf16().collect();
    (0..prefix.len().saturating_sub(3)).find(|&index| {
        prefix[index..].starts_with(&needle)
            && !is_word(index.checked_sub(1).and_then(|before| prefix.get(before)))
            && !is_word(prefix.get(index + 4))
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{Map, Value, json};

    use super::*;

    #[test]
    fn a_blank_command_is_empty_and_an_overlong_one_unparseable() {
        assert_eq!(analyze_bash_command("  \n"), BashCommandAnalysis::default());
        assert!(is_bash_command_permission_safe(&analyze_bash_command("")));
        assert!(analyze_bash_command(&"x".repeat(10_001)).has_parse_errors);
        let analysis = analyze_bash_command("  ls -la /some/dir\n");
        assert!(is_bash_command_permission_safe(&analysis));
        let command = &analysis.commands[0];
        assert_eq!(command.command_text, "ls -la /some/dir");
        assert_eq!(
            command
                .words
                .iter()
                .map(|word| (word.start, word.end))
                .collect::<Vec<_>>(),
            [(2, 4), (5, 8), (9, 18)]
        );
        assert_eq!(BashCommandOperator::PipeAnd.as_str(), "|&");
    }

    #[test]
    fn a_line_the_original_cannot_answer_is_unparseable() {
        // `$'...\` with the backslash last: the original's lexer never returns (main parse).
        assert_eq!(analyze_bash_command_checked("echo $'a\\"), Err(Unreadable));
        // The same inside a substitution: the original hangs when it reads the word's parts
        // (`timeout 8 ./x js` on analyzeBashCommand of this line exits 124).
        assert_eq!(
            analyze_bash_command_checked("echo $(echo $'a\\x"),
            Err(Unreadable)
        );
        assert!(analyze_bash_command("echo $(echo $'a\\x").has_parse_errors);
        // An unterminated backtick ending in `>`: the redirect target deep inside recurses
        // forever, but the analysis never reads it; the original answers (dynamic word).
        let answered = analyze_bash_command_checked("a `b>").expect("the original answers");
        assert!(answered.analysis.has_dynamic_words && answered.analysis.has_parse_errors);
    }

    #[test]
    fn a_line_the_parser_stops_early_on_is_unparseable_here_unlike_the_original() {
        let rm = ["r", "m"].concat();
        for line in [
            format!("ls; valueOf; {rm} -rf build"),
            format!("ls; toString; {rm} -f x"),
            format!("ls; fi; {rm} -f x"),
            format!("cat f; done; {rm} -rf build"),
            format!("ls; ) {rm} -f x"),
            "toString".to_string(),
        ] {
            let original = analyze_bash_command_checked(&line).expect("the original answers");
            assert!(original.stopped_early, "{line}");
            assert!(!original.analysis.has_parse_errors, "{line}");
            assert!(analyze_bash_command(&line).has_parse_errors, "{line}");
        }
        let whole = analyze_bash_command_checked("ls; pwd").expect("the original answers");
        assert!(!whole.stopped_early);
        assert_eq!(analyze_bash_command("ls; pwd").commands.len(), 2);
    }

    /// The analysis as `JSON.stringify` prints the original's object.
    fn analysis_json(analysis: &BashCommandAnalysis) -> String {
        let commands: Vec<Value> = analysis
            .commands
            .iter()
            .map(|command| {
                let mut object = Map::new();
                let words: Vec<Value> = command
                    .words
                    .iter()
                    .map(|word| {
                        json!({ "value": word.value, "dynamic": word.dynamic,
                            "hasUnquotedGlob": word.has_unquoted_glob, "start": word.start, "end": word.end })
                    })
                    .collect();
                object.insert("words".to_string(), Value::from(words));
                object.insert("argv".to_string(), json!(command.argv));
                object.insert("commandText".to_string(), json!(command.command_text));
                let env: Vec<Value> = command
                    .env_assignments
                    .iter()
                    .map(|assignment| {
                        let mut entry = Map::new();
                        if let Some(name) = &assignment.name {
                            entry.insert("name".to_string(), json!(name));
                        }
                        if let Some(value) = &assignment.value {
                            entry.insert("value".to_string(), json!(value));
                        }
                        Value::Object(entry)
                    })
                    .collect();
                object.insert("envAssignments".to_string(), Value::from(env));
                object.insert(
                    "hasAssignmentPrefix".to_string(),
                    json!(command.has_assignment_prefix),
                );
                object.insert(
                    "hasDynamicWords".to_string(),
                    json!(command.has_dynamic_words),
                );
                object.insert("hasRedirects".to_string(), json!(command.has_redirects));
                object.insert("name".to_string(), json!(command.name));
                if let Some(operator) = command.operator_before {
                    object.insert("operatorBefore".to_string(), json!(operator.as_str()));
                }
                let redirects: Vec<Value> = command
                    .redirects
                    .iter()
                    .map(|redirect| {
                        let mut entry = Map::new();
                        if let Some(fd) = redirect.file_descriptor {
                            entry.insert(
                                "fileDescriptor".to_string(),
                                zc_json::number::canonical(fd).map_or(Value::Null, Value::Number),
                            );
                        }
                        entry.insert("operator".to_string(), json!(redirect.operator));
                        entry.insert("target".to_string(), json!(redirect.target));
                        Value::Object(entry)
                    })
                    .collect();
                object.insert("redirects".to_string(), Value::from(redirects));
                Value::Object(object)
            })
            .collect();
        zc_json::stringify::to_string(&json!({
            "commands": commands,
            "hasDynamicWords": analysis.has_dynamic_words,
            "hasParseErrors": analysis.has_parse_errors,
            "hasRedirects": analysis.has_redirects,
            "hasUnsupportedSyntax": analysis.has_unsupported_syntax,
            "unsupportedNodeTypes": analysis.unsupported_node_types,
        }))
    }

    /// The command lines of the analysis table, one per line; lanes/t2/parser_subset_probe.ts
    /// reads this block from this file. Escapes as in zc_libs::bash::parser's case block: `\\`
    /// one backslash, `\n` line feed, `\t` tab, `\r` carriage return, `\s` space, `\e{HEX}` a
    /// code point; any other backslash stays.
    const ANALYSIS_CASES: &str = r##"
ls
ls -la
  ls   -la  /some/dir
ls | wc -l
cat f | grep x
ls -la | head -n 3 | sort
ls |& cat
ls && pwd || echo no
ls; pwd
ls\npwd
ls &
ls & pwd
cd /some/dir && rm -f x
ls; rm -f y
echo a > f
echo a >> f 2>&1
cat < f
cat <<EOF\nhello\nEOF
cat <<EOF\n$HOME\nEOF
cat <<'EOF'\n$HOME\nEOF
cat <<< "here"
ls 2>/dev/null
ls > "$f"
ls > $(echo f)
x=1 ls
x=1 y=$(pwd) ls
a=1
a=(1 2)
export a=1
FOO=bar env
ls "a b" 'c d' e\ f
ls $HOME ${x} $(pwd) `pwd` $((1+2))
ls "$x" "$(pwd)" "a$x"
ls *.rs ?x [ab] {a,b} ~ ~/x
ls "*.rs" '*.rs' \*.rs
ls a*"b" "a"*
ls @(a|b) !(x)
ls <(cat f)
diff <(a) >(b)
time ls -la
time -p ls
time ls | wc
time ! ls
! ls
(ls)
{ ls; }
{ ls; } > f
( ls ) | wc
if true; then ls; fi
for x in a b; do echo $x; done
while true; do ls; done
case x in a) ls;; esac
f() { ls; }
function f { ls; }
[[ -f x ]]
[[ -f x ]] && cat x
((x++))
for ((i=0;i<3;i++)); do :; done
select x in a; do :; done
coproc cat
[ -f x ] && cat x
test -d dir; echo $?
git status --short && git diff
git log --oneline -5 | head -n 3
find . -name '*.rs' | xargs wc -l
sed -n '1,5p' f
grep -rn foo src | head
echo $'a\\nb' $"loc"
ls 'unterminated
ls "unterminated
ls `unterminated
ls $(
(ls
ls; fi; pwd
ls; toString; pwd
toString
x=1 if
ls }
ls 3>&1 1>&2 2>&3
ls {fd}>f
ls >| f &> g &>> h <> i <& 0 >& 2
echo hi > /dev/null
cat f | tee g > /dev/null
rm -f x
rm -f a b c
git push --force
npm run build && npm test
cargo build 2>&1 | tail -5
tcc -run x.c
echo "a $(b) c"
echo ${x:-$(rm -f y)}
ls -- -x
nohup cmd > out 2>&1 &
exec 3>&1
"##;

    /// Fragments of the seeded random rows (same escapes; no bare `$`, no `$'`).
    const ANALYSIS_FRAGMENTS: &str = r##"
ls
cat
rm
git
echo
time
-la
-f
x
f
\s
\s
\s
\n
;
&
|
|&
&&
||
(
)
{
}
$(
`
'
"
\\
>
>>
<
2>&1
<<EOF\nb\nEOF\n
<<<
<(
=
a=
$x
${x}
*
?
[a]
{a,b}
~
!
if
then
fi
do
done
[[
]]
((
))
#
toString
"##;

    fn decode_line(line: &str) -> String {
        let chars: Vec<char> = line.chars().collect();
        let mut out = String::new();
        let mut i = 0;
        while i < chars.len() {
            if chars[i] == '\\' && i + 1 < chars.len() {
                let replacement = match chars[i + 1] {
                    '\\' => Some('\\'),
                    'n' => Some('\n'),
                    't' => Some('\t'),
                    'r' => Some('\r'),
                    's' => Some(' '),
                    _ => None,
                };
                if let Some(c) = replacement {
                    out.push(c);
                    i += 2;
                    continue;
                }
                if chars[i + 1] == 'e' && chars.get(i + 2) == Some(&'{') {
                    let close = (i + 3..chars.len())
                        .find(|&j| chars[j] == '}')
                        .expect("an escape of the case block is closed");
                    let hex: String = chars[i + 3..close].iter().collect();
                    let code = u32::from_str_radix(&hex, 16).expect("a hex code point");
                    out.push(char::from_u32(code).expect("a valid code point"));
                    i = close + 1;
                    continue;
                }
            }
            out.push(chars[i]);
            i += 1;
        }
        out
    }

    fn block(text: &str) -> Vec<String> {
        text.split('\n')
            .filter(|line| !line.is_empty())
            .map(decode_line)
            .collect()
    }

    /// The rows of lanes/t2/parser_subset_probe.ts: the case block, then seeded random rows.
    fn probe_inputs() -> Vec<String> {
        let mut rows = block(ANALYSIS_CASES);
        let fragments = block(ANALYSIS_FRAGMENTS);
        let mut state: u32 = 0x2545_f491;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state
        };
        for _ in 0..3000 {
            let n = 1 + next() % 12;
            let row: String = (0..n)
                .map(|_| fragments[(next() as usize) % fragments.len()].as_str())
                .collect();
            rows.push(row);
        }
        rows
    }

    fn fnv(text: &str) -> String {
        let mut hash: u32 = 0x811c_9dc5;
        for unit in text.encode_utf16() {
            hash ^= unit as u32;
            hash = hash.wrapping_mul(0x0100_0193);
        }
        format!("{hash:08x}")
    }

    /// `./x js lanes/t2/parser_subset_probe.ts` prints the row count and the combined digest
    /// (FNV-1a 32 over the row digests; a row digest is FNV-1a 32 over the UTF-16 units of
    /// `JSON.stringify(analyzeBashCommand(row))`, `throws!!` where the original throws).
    #[test]
    fn the_analysis_equals_the_original_for_every_row_of_the_differential_table() {
        let rows = probe_inputs();
        let mut all = String::new();
        let mut lines = String::new();
        for (index, input) in rows.iter().enumerate() {
            let (digest, json) = match analyze_bash_command_checked(input) {
                Ok(original) => {
                    let json = analysis_json(&original.analysis);
                    (fnv(&json), json)
                }
                Err(Unreadable) => ("throws!!".to_string(), String::new()),
            };
            lines.push_str(&format!("{index}\t{digest}\t{input:?}\t{json}\n"));
            all.push_str(&digest);
        }
        let combined = fnv(&all);
        let original = (3094, "0d01cf15");
        if (rows.len(), combined.as_str()) != original {
            let mut path = std::env::current_exe().expect("the test executable");
            path.set_file_name(format!("analysis-rows-{}.txt", std::process::id()));
            std::fs::write(&path, &lines).expect("the row file is written");
            panic!(
                "rows {} combined {combined}, original {original:?}; rows in {}",
                rows.len(),
                path.display()
            );
        }
    }
}
