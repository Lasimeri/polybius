//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-command-parser.ts`: what a Bash
//! command consists of, as far as a decision about it may rely on.
//!
//! NOT YET PORTED (lane t2, stage 3): the shell parser (the `unbash` package the original
//! calls). Until it lands, this file reads exactly one subset of command lines itself, the
//! simple commands, and reports every other command that is not blank as unparseable
//! (`has_parse_errors`), which is the original's answer for a command its parser rejects and
//! which every caller reads as "nothing is known" (approval needed, no semantic reading of exit
//! status 1, not silent).
//!
//! The simple subset, decided by a differential table against the real analysis (unbash 4.0.1,
//! lanes/t2/parser_subset_probe.ts, 446 inputs, see the test): after leading and trailing runs
//! of spaces, tabs and line feeds, the line is words separated by spaces or tabs; every
//! character of a word is an ASCII letter or digit, one of `- _ . / , : = @ % + ^`, or a
//! non-ASCII alphanumeric character; the first word contains no `=` (that would be an
//! assignment prefix) and is not one of the shell's reserved words (`!`, `[[`, `]]`, `{`, `}`,
//! `case`, `coproc`, `do`, `done`, `elif`, `else`, `esac`, `fi`, `for`, `function`, `if`, `in`,
//! `select`, `then`, `time`, `until`, `while`). Such a line is one command whose words are its
//! literal words, with UTF-16 positions in the line, exactly as the original reports it.

use zc_json::number::is_js_whitespace;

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

const MAX_BASH_PARSE_LENGTH: usize = 10_000;

/// The words that the shell reads as syntax in command position.
const SHELL_RESERVED_WORDS: [&str; 22] = [
    "!", "[[", "]]", "{", "}", "case", "coproc", "do", "done", "elif", "else", "esac", "fi", "for",
    "function", "if", "in", "select", "then", "time", "until", "while",
];

/// Reads a command line (see the module text: the simple subset, else unparseable).
pub fn analyze_bash_command(command: &str) -> BashCommandAnalysis {
    if command.trim_matches(is_js_whitespace).is_empty() {
        return BashCommandAnalysis::default();
    }
    if zc_json::utf16::len(command) > MAX_BASH_PARSE_LENGTH {
        return unparseable();
    }
    analyze_simple_command(command).unwrap_or_else(unparseable)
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

fn is_line_edge(character: char) -> bool {
    matches!(character, ' ' | '\t' | '\n')
}

fn is_simple_word_character(character: char) -> bool {
    character.is_ascii_alphanumeric()
        || matches!(
            character,
            '-' | '_' | '.' | '/' | ',' | ':' | '=' | '@' | '%' | '+' | '^'
        )
        || (!character.is_ascii() && character.is_alphanumeric())
}

/// The analysis of a line of the simple subset, `None` for any other line.
fn analyze_simple_command(command: &str) -> Option<BashCommandAnalysis> {
    let leading = command.len() - command.trim_start_matches(is_line_edge).len();
    let body = command.trim_matches(is_line_edge);
    let mut spans: Vec<(usize, usize, String)> = Vec::new();
    let mut current: Option<(usize, String)> = None;
    // Every character before the body is a one-unit ASCII edge character.
    let mut offset = leading;
    for character in body.chars() {
        if character == ' ' || character == '\t' {
            if let Some((start, text)) = current.take() {
                spans.push((start, offset, text));
            }
            offset += 1;
            continue;
        }
        if !is_simple_word_character(character) {
            return None;
        }
        current
            .get_or_insert_with(|| (offset, String::new()))
            .1
            .push(character);
        offset += character.len_utf16();
    }
    if let Some((start, text)) = current.take() {
        spans.push((start, offset, text));
    }
    let first = spans.first()?.2.as_str();
    if first.contains('=') || SHELL_RESERVED_WORDS.contains(&first) {
        return None;
    }
    let words: Vec<CommandWord> = spans
        .iter()
        .map(|(start, end, text)| literal_posix_word(text, *start, *end))
        .collect();
    let argv: Vec<String> = words.iter().map(|word| word.value.clone()).collect();
    let start = words.first().map_or(0, |word| word.start);
    let end = words.last().map_or(0, |word| word.end);
    Some(BashCommandAnalysis {
        commands: vec![BashCommandInvocation {
            name: argv[0].clone(),
            command_text: zc_json::utf16::slice(command, start as i64, end as i64),
            words,
            argv,
            env_assignments: Vec::new(),
            has_assignment_prefix: false,
            has_dynamic_words: false,
            has_redirects: false,
            operator_before: None,
            redirects: Vec::new(),
        }],
        ..BashCommandAnalysis::default()
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{Map, Value, json};

    use super::*;

    #[test]
    fn a_blank_command_is_empty_and_syntax_beyond_the_subset_is_unparseable() {
        assert_eq!(analyze_bash_command("  \n"), BashCommandAnalysis::default());
        assert!(is_bash_command_permission_safe(&analyze_bash_command("")));
        for command in [
            "ls | wc",
            "ls > x",
            "a=b ls",
            "time ls",
            "echo $HOME",
            "ls 'a b'",
        ] {
            let analysis = analyze_bash_command(command);
            assert!(
                analysis.has_parse_errors && analysis.commands.is_empty(),
                "{command}"
            );
            assert!(!is_bash_command_permission_safe(&analysis));
        }
        let analysis = analyze_bash_command("  ls -la /some/dir\n");
        assert!(is_bash_command_permission_safe(&analysis));
        let command = &analysis.commands[0];
        assert_eq!((command.name.as_str(), command.argv.len()), ("ls", 3));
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
        assert!(analyze_bash_command(&"x".repeat(10_001)).has_parse_errors);
    }

    /// The analysis as `JSON.stringify` prints the original's object (key order, `undefined`
    /// left out).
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
                object.insert("envAssignments".to_string(), json!([]));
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
                object.insert("redirects".to_string(), json!([]));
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

    /// The generator of lanes/t2/parser_subset_probe.ts, row for row.
    fn probe_inputs() -> Vec<String> {
        let cp = |code: u32| {
            char::from_u32(code)
                .expect("a valid code point")
                .to_string()
        };
        let e = cp(0xe9);
        let nihon = format!("{}{}", cp(0x65e5), cp(0x672c));
        let smile = cp(0x1f600);
        let first: Vec<String> = [
            "ls",
            "git",
            "tcc",
            "cat",
            "echo",
            "rm",
            "mkdir",
            "grep",
            "rg",
            "sed",
            "find",
            "diff",
            "test",
            "[",
            "make",
            "cd",
            "pwd",
            "true",
            ":",
            "if",
            "then",
            "else",
            "elif",
            "fi",
            "case",
            "esac",
            "for",
            "select",
            "while",
            "until",
            "do",
            "done",
            "in",
            "function",
            "time",
            "coproc",
            "[[",
            "]]",
            "!",
            "{",
            "}",
            "declare",
            "export",
            "local",
            "readonly",
            "typeset",
            "alias",
            "eval",
            "exec",
            "command",
            "builtin",
            "let",
            "a=b",
            "1a=b",
            "=a",
            "x=",
            "./run.sh",
            "/usr/bin/env",
            "-x",
        ]
        .iter()
        .map(|word| word.to_string())
        .chain([format!("caf{e}"), nihon.clone(), smile.clone()])
        .chain(
            ["a.b", "x+y", "%a", "@a", "^a", ",a", "a]", "a:b", "--"]
                .iter()
                .map(|word| word.to_string()),
        )
        .collect();
        let args: Vec<String> = [
            "-la",
            "/some/dir",
            "status",
            "-run",
            "x.c",
            "a.b",
            "foo_bar",
            "a-b",
            "./x",
            "../y",
            "a=b",
            "=a",
            "%x",
            "@x",
            "+x",
            "^x",
            ",x",
            ":x",
            "x:y",
            "a]b",
            "]",
        ]
        .iter()
        .map(|word| word.to_string())
        .chain([format!("caf{e}"), nihon.clone(), smile.clone()])
        .chain(
            [
                "'q'", "\"q\"", "\\x", "$x", "`x`", "a;b", "a&b", "a|b", "(x)", "{x}", "a<b",
                "a>b", "*.c", "a?", "[ab]", "~", "~/x", "#c", "a#b", "!x", "a!b", "a{b", "a}b",
                "x\ny", "--", "-", "--flag=v", "0", "-1", "2>x", "a\\", "if", "then", "in", "time",
                "!",
            ]
            .iter()
            .map(|word| word.to_string()),
        )
        .collect();
        let pair: Vec<String> = ["-la", "/some/dir", "x.c", "a=b", ":x"]
            .iter()
            .map(|word| word.to_string())
            .chain([format!("caf{e}")])
            .chain(["--", "-", "0", "if"].iter().map(|word| word.to_string()))
            .collect();
        let spaces: Vec<String> = [" ", "  ", "\t", " \t ", "\r", "\u{b}", "\u{c}"]
            .iter()
            .map(|space| space.to_string())
            .chain([cp(0xa0), "\n".to_string(), " \n".to_string()])
            .collect();
        let mut edges: Vec<String> = [
            "  ls -la  ",
            "\tls\t",
            "ls -la\n",
            "\nls",
            "ls\n\n",
            " ls",
            "ls ",
            "ls\t-la\t/x",
            "ls  -la   /x",
            "ls -la #c",
            "ls -la;",
            "ls -la &",
            "ls -la && pwd",
            "ls | wc",
            "ls > x",
            "(ls)",
            "{ ls; }",
            "ls `pwd`",
            "ls $(pwd)",
            "ls \"a b\"",
            "ls 'a b'",
            "ls a\\ b",
            "x=1 ls",
            "time ls -la",
            "! ls",
            "ls -- -x",
            "git status --short",
            "tcc -run x.c",
            "git -C /r log --oneline -5",
            "find . -name x",
            "sed -i s/a/b/ f",
            "grep -rn foo src",
            "rm -rf build",
            "",
            ". x",
            ".. y",
            "- x",
            "% x",
            "^ x",
            "+ x",
            "@ x",
            ", x",
            "_ x",
            "__x y",
            "x_ y",
            "A=b c",
            "a+=b c",
            "ab=1",
        ]
        .iter()
        .map(|edge| edge.to_string())
        .collect();
        edges.extend([
            format!("ls {}", cp(0x3bb)),
            format!("{} x", cp(0x416)),
            format!("ls e{}", cp(0x301)),
            format!("ls {}x", cp(0x2028)),
            format!("ls x{}", cp(0xfeff)),
        ]);
        edges.extend(
            [
                "make -j8 all",
                "cargo test --workspace",
                "npm run build:prod",
                "tar -xzf a.tar.gz -C dir",
                "chmod 0755 f",
                "git commit -m wip",
                "rm -rf /",
                "rm -fr x",
                "rm -r -f x",
                "ssh user@host",
                "curl https://x.y/z?a=b",
            ]
            .iter()
            .map(|edge| edge.to_string()),
        );
        let mut rows = Vec::new();
        rows.extend(first.iter().cloned());
        rows.extend(first.iter().map(|word| format!("{word} -la")));
        rows.extend(args.iter().map(|word| format!("ls {word}")));
        rows.extend(args.iter().map(|word| format!("{word} ls")));
        for a in &pair {
            for b in &pair {
                rows.push(format!("echo {a} {b}"));
            }
        }
        rows.extend(spaces.iter().map(|space| format!("ls{space}-la")));
        rows.extend(spaces.iter().map(|space| format!("{space}ls{space}")));
        rows.extend(edges);
        rows
    }

    /// First 8 hex digits of SHA-256 over `JSON.stringify(analyzeBashCommand(input))`, per row
    /// of the probe, printed by the original (`./x js lanes/t2/parser_subset_probe.ts`).
    const ORIGINAL_DIGESTS: [&str; 45] = [
        "2d3bf6c05a9f0aa0e99771a2f1e596fb1ec2cf18583e7565db573fb7d829e844e99a7bdef37cc15b",
        "5dfa211b5953ba57bb4be23c0870ed6471def4018173cbe168fc87c5b17bf81260a4221843390ef3",
        "ae048b49ae048b49ae048b49ae048b497f39c733ae048b49fca69195ea977c75ca1a3c7aca1a3c7a",
        "ae048b49ae048b49ae048b4912e8e54fae048b497fbf1307f113ca7bae048b49ae048b49e0fe02a4",
        "ae048b496bf402104045d2b9d2a12be92a9cea128c2084577b74c94d0afe7e9e43a50252593a7830",
        "c618d15cc326af5c06685234b339c625fa0210e0b031bbc2b025ca9f6b5c249bc7c931ddacecab2e",
        "f4e9eec7c3007bf44e0ce3e6df3f9e75b77552b45cad1265cc009afff186798052b89bd78e60059a",
        "ad6cddce31a19d3154b5ab50584dca261229e114a6fe4ef5d6331f7385fd73bb56ad87a25242837e",
        "26c622af2a22b291adee97684275b73f3852b37925b226eaa711e8ef4dac734d095284374a4727b9",
        "43390ef3ae048b49ae048b49ae048b49ae048b497f39c733ae048b49fca69195ea977c75ca1a3c7a",
        "ca1a3c7aae048b49ae048b49ae048b4912e8e54f0152b18a7fbf1307f113ca7bae048b49d803bf78",
        "e0fe02a4ae048b495684baa5256bc975082be167e39675d57f65b50ad09f3fb01994e4fa73db9106",
        "2dec053e954290220bd92f3c9e40b06c653902327f29b3387bd46d6227900caf718c89ae93cf3bbd",
        "946c519de4515b92931bec83a85500ea172068f9aae92ab09131492b86c7316feca385f6becaef45",
        "38c6346bbf78350f31a19d31aeda9b805060b505dd8bf20e256300378bd02f4257767155d198b2a1",
        "fedad5970b08122b8e632a04564a57210993f11d22a888c3773262591866797efc812018b6d0db4f",
        "bc5f865009c470addf3adc1e22ec740218ff31df052f0f19c9e0d9be6dbd32d626d6a3968be12c54",
        "c4d2d26db27fd42826a65aa1415d4e3b471124d6479ef9d96efbb386bf5a42a8fc44d078859e4d88",
        "d99d25d6f6a1fbe3fa0fe6782d3bf6c0440efed16c30cfbf70e987a768285253fe002d4c48dee36b",
        "e6d4ce1b7e98b6b5119db82040cc597576c248a530ae78944f9a84c039b271ff38d3bfd364a71cca",
        "196d688e0eb74bbad1be720472534f971e382980befdede17cab98315ffdbdf46bbd401872015b71",
        "efc22eb7cd6a17d1cd6a2461f20e100a6d187f916c027e129131dbda96518aa5a4742d17004b80d8",
        "be26582d94eb5d99700e595fbaf0291edc4ff9020ad62174285735bb40862a12f071a7420f118eb8",
        "c8337296eccc7a8c33bb4ed1b711250b5a0db542174226e2adf4581995f42b92d575b2f3656e8e8f",
        "5abfc0bd13f26cf5161d904aae048b4982d2c2e8b196971b4932df83ddbf327bcc82c0f6dfdbff8b",
        "8ebbd05480bd638cc67371434aa7a33973e3d0b796e9976b4583319a43390ef3ae048b49ae048b49",
        "8f7692b5b6da661106eb98191b1d17e30d5cc70f4db13dd83d5a100badc8968cdcb7a057895c1edb",
        "b29a5cc8e33bd9be7c62829d908fc8010032edb0ab67a24dd96f5ba20b1561cc8ad4d58ad373fcf2",
        "3939402cc1293f8208ff1f5f942e6c203c85cfb593802c8ea8fcdf673e5515077e2ac0a1a1c7e3df",
        "5fcd9bda7b5eb5d1f65a6b7304391c2baf306dc5dddb715784b0da5bbff35f93db6e0df41d6abe1a",
        "56e65808df20804b5a181a2bda3d8257bb7d553a2b9e2e50c101202ce7c216015de2aa4dadf09a1c",
        "5fb85724096b49dc3a9086f59f9aded0e6efbef11616947597dc41926bb4eec2370d9612a1993e62",
        "010cc535bf11ad133df83e552a6ea04c077b0d7446e76fd5f89f04ca7ff4f4b16c2803331847102f",
        "1e711e7ea1c7b2987471ee2a81d0ec0e635ec5167611bea15f926d65bd4f2f25960a1962e2aae329",
        "0e7262fd92107258057226bf7a0f091c77a7c12c477e73d187a4386ba2d3bff8a82e735108d439b9",
        "08f582c3f515affac45c7987b097fa4855500583ac10427e87f2930402590510b3db577e642bda53",
        "c8187a9954bde36131a19d3107058a63e285dbe00a760bfc128d5e86d543e939b758520847a754c5",
        "dc495523bb20aa4e28d24a80b6da661128d24a801a314a71505d98a2129715705402692e85453cc2",
        "28d24a80b6da6611a98a14a228d24a8031a19d3128d24a802d3bf6c028d24a802d3bf6c0f9ddc9f7",
        "0834875831a19d3131a19d31ffda7611bceaea48c5dcf8e89ef135905a0db542c2f12ed8bce6cb6f",
        "4d6a5ea4bf47f53b654197ae48653f618366564a9b3ca2b0b6da6611d21379cc32677d8aceab097e",
        "5e802465ad76712debedc160d6e7a7fac2fed4efae048b4941e9106e1c120f3128618b97a8ed294c",
        "23c65f208149ba6513c09fc1621ef89bfde41bdb30b6685c9acbff931326a020d18cbb2bc9d24282",
        "fca5c8ac2ef4d2f0b3c0124879acb48224ef87d73299c094fb0aff3d26f39108e9de9caecc83aae3",
        "28e61a73f407e008381d197642cee18fb34bd49ac09cdb11",
    ];

    #[test]
    fn the_simple_subset_equals_the_original_analysis_field_by_field() {
        let digests = ORIGINAL_DIGESTS.concat();
        let rows = probe_inputs();
        assert_eq!(rows.len(), 446, "the generator mirrors the probe");
        assert_eq!(digests.len(), rows.len() * 8);
        let mut accepted = 0;
        for (index, input) in rows.iter().enumerate() {
            let analysis = analyze_bash_command(input);
            if !is_bash_command_permission_safe(&analysis) || analysis.commands.is_empty() {
                continue;
            }
            accepted += 1;
            let ours =
                &crate::tool::handlers::tool_perf::sha256_hex(analysis_json(&analysis).as_bytes())
                    [..8];
            assert_eq!(
                ours,
                &digests[index * 8..index * 8 + 8],
                "row {index} {input:?}: {}",
                analysis_json(&analysis)
            );
        }
        // 370 rows are a single plain command in the original; the subset reads 287 of them
        // (the rest use quotes, globs, brackets, braces, tildes, comments, `!`, a backslash,
        // control characters, a no-break space or emoji, which stay unparseable here).
        assert_eq!(accepted, 287);
    }
}
