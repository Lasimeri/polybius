//! Port of `unbash` 4.0.1 `dist/types.d.ts`: the syntax tree, plus `to_json`, the tree as
//! `JSON.stringify` prints the original's objects (key order of their creation, `undefined`
//! fields left out).
//!
//! Positions are UTF-16 code unit offsets into the source, equal to the JavaScript indexes.
//! Differences from the original's shapes, none visible in the printed tree:
//! - Strings are Rust strings: a lone surrogate (which the lexer never leaves behind for a
//!   source that is a Rust string) would become U+FFFD.
//! - The internal `inner`/`innerStart` fields of a substitution are not kept: the original clears
//!   them once it has parsed the substitution's script, which happens for every substitution.
//! - `ArithmeticCommand.expression` and `ArithmeticFor.initialize/test/update` are getters in the
//!   original (left out by `JSON.stringify`); here they are fields, computed when the node is
//!   built, and `to_json` prints them after the node's own fields (as the differential probe
//!   lanes/t2/unbash_probe.ts prints the original's getters).

use serde_json::{Map, Value};

/// A word of the command line.
#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    /// The word's source text.
    pub text: String,
    /// Start offset.
    pub pos: usize,
    /// End offset.
    pub end: usize,
    /// The word's structure; `None` for a plain literal word.
    pub parts: Option<Vec<WordPart>>,
    /// The word with quotes removed (expansions kept as written).
    pub value: String,
    /// The parts could not be computed: the original throws (stack overflow) or never returns
    /// when it reads `parts` or `value` of this word. `parts` is then `None` and `value` the
    /// text.
    pub unresolved: bool,
}

/// The `slice` of a `${name:offset:length}` expansion.
#[derive(Debug, Clone, PartialEq)]
pub struct ParameterSlice {
    pub offset: Word,
    pub length: Option<Word>,
}

/// The `replace` of a `${name/pattern/replacement}` expansion.
#[derive(Debug, Clone, PartialEq)]
pub struct ParameterReplace {
    pub pattern: Word,
    pub replacement: Word,
}

/// `${...}`.
#[derive(Debug, Clone, PartialEq)]
pub struct ParameterExpansionPart {
    pub text: String,
    pub parameter: String,
    pub index: Option<String>,
    pub indirect: Option<bool>,
    pub length: Option<bool>,
    pub operator: Option<String>,
    pub operand: Option<Word>,
    pub slice: Option<ParameterSlice>,
    pub replace: Option<ParameterReplace>,
}

/// One structural piece of a word. The children of `DoubleQuoted` and `LocaleString` are only
/// `Literal`, `SimpleExpansion`, `ParameterExpansion`, `CommandExpansion` and
/// `ArithmeticExpansion` (the original's `DoubleQuotedChild`).
#[derive(Debug, Clone, PartialEq)]
pub enum WordPart {
    Literal {
        value: String,
        text: String,
    },
    SingleQuoted {
        value: String,
        text: String,
    },
    DoubleQuoted {
        text: String,
        parts: Vec<WordPart>,
    },
    AnsiCQuoted {
        text: String,
        value: String,
    },
    LocaleString {
        text: String,
        parts: Vec<WordPart>,
    },
    SimpleExpansion {
        text: String,
    },
    ParameterExpansion(Box<ParameterExpansionPart>),
    /// `$(...)`, `` `...` ``, `${ ...; }`, `${| ...; }`. `script` is `None` only when the
    /// nesting limit of the parser was reached (the whole parse then fails).
    CommandExpansion {
        text: String,
        script: Option<Box<Script>>,
    },
    ArithmeticExpansion {
        text: String,
        expression: Option<Box<ArithmeticExpression>>,
    },
    /// `<(...)` or `>(...)`; `operator` is `<` or `>`.
    ProcessSubstitution {
        text: String,
        operator: String,
        script: Option<Box<Script>>,
    },
    /// `?(...)`, `*(...)`, `+(...)`, `@(...)`, `!(...)`.
    ExtendedGlob {
        text: String,
        operator: String,
        pattern: String,
    },
    BraceExpansion {
        text: String,
    },
}

impl WordPart {
    /// The part's `type`.
    pub fn type_name(&self) -> &'static str {
        match self {
            WordPart::Literal { .. } => "Literal",
            WordPart::SingleQuoted { .. } => "SingleQuoted",
            WordPart::DoubleQuoted { .. } => "DoubleQuoted",
            WordPart::AnsiCQuoted { .. } => "AnsiCQuoted",
            WordPart::LocaleString { .. } => "LocaleString",
            WordPart::SimpleExpansion { .. } => "SimpleExpansion",
            WordPart::ParameterExpansion(_) => "ParameterExpansion",
            WordPart::CommandExpansion { .. } => "CommandExpansion",
            WordPart::ArithmeticExpansion { .. } => "ArithmeticExpansion",
            WordPart::ProcessSubstitution { .. } => "ProcessSubstitution",
            WordPart::ExtendedGlob { .. } => "ExtendedGlob",
            WordPart::BraceExpansion { .. } => "BraceExpansion",
        }
    }

    /// The part's source text.
    pub fn text(&self) -> &str {
        match self {
            WordPart::Literal { text, .. }
            | WordPart::SingleQuoted { text, .. }
            | WordPart::DoubleQuoted { text, .. }
            | WordPart::AnsiCQuoted { text, .. }
            | WordPart::LocaleString { text, .. }
            | WordPart::SimpleExpansion { text }
            | WordPart::CommandExpansion { text, .. }
            | WordPart::ArithmeticExpansion { text, .. }
            | WordPart::ProcessSubstitution { text, .. }
            | WordPart::ExtendedGlob { text, .. }
            | WordPart::BraceExpansion { text } => text,
            WordPart::ParameterExpansion(part) => &part.text,
        }
    }
}

/// An arithmetic expression (`$((...))`, `((...))`, `for ((...))`).
#[derive(Debug, Clone, PartialEq)]
pub enum ArithmeticExpression {
    Binary {
        pos: usize,
        end: usize,
        operator: String,
        left: Box<ArithmeticExpression>,
        right: Box<ArithmeticExpression>,
    },
    Unary {
        pos: usize,
        end: usize,
        operator: String,
        operand: Box<ArithmeticExpression>,
        prefix: bool,
    },
    Ternary {
        pos: usize,
        end: usize,
        test: Box<ArithmeticExpression>,
        consequent: Box<ArithmeticExpression>,
        alternate: Box<ArithmeticExpression>,
    },
    Group {
        pos: usize,
        end: usize,
        expression: Box<ArithmeticExpression>,
    },
    Word {
        pos: usize,
        end: usize,
        value: String,
    },
    /// `$(...)` inside arithmetic. `inner` is the text between the parentheses until the
    /// script is parsed (then `None`, as in the original).
    CommandExpansion {
        pos: usize,
        end: usize,
        text: String,
        inner: Option<String>,
        script: Option<Box<Script>>,
    },
}

impl ArithmeticExpression {
    /// Start offset.
    pub fn pos(&self) -> usize {
        match self {
            ArithmeticExpression::Binary { pos, .. }
            | ArithmeticExpression::Unary { pos, .. }
            | ArithmeticExpression::Ternary { pos, .. }
            | ArithmeticExpression::Group { pos, .. }
            | ArithmeticExpression::Word { pos, .. }
            | ArithmeticExpression::CommandExpansion { pos, .. } => *pos,
        }
    }

    /// End offset.
    pub fn end(&self) -> usize {
        match self {
            ArithmeticExpression::Binary { end, .. }
            | ArithmeticExpression::Unary { end, .. }
            | ArithmeticExpression::Ternary { end, .. }
            | ArithmeticExpression::Group { end, .. }
            | ArithmeticExpression::Word { end, .. }
            | ArithmeticExpression::CommandExpansion { end, .. } => *end,
        }
    }
}

/// `NAME=value` in front of a command (or as an argument of a declaration).
#[derive(Debug, Clone, PartialEq)]
pub struct AssignmentPrefix {
    pub pos: usize,
    pub end: usize,
    pub text: String,
    pub name: Option<String>,
    pub value: Option<Word>,
    pub append: Option<bool>,
    pub index: Option<String>,
    pub array: Option<Vec<Word>>,
}

/// A redirection. `operator` is one of `>`, `>>`, `<`, `<<`, `<<-`, `<<<`, `<>`, `<&`, `>&`,
/// `>|`, `&>`, `&>>`.
#[derive(Debug, Clone, PartialEq)]
pub struct Redirect {
    pub pos: usize,
    pub end: usize,
    pub operator: String,
    pub target: Option<Word>,
    /// A JavaScript number (`Number.parseInt` of the digits).
    pub file_descriptor: Option<f64>,
    pub variable_name: Option<String>,
    pub content: Option<String>,
    pub heredoc_quoted: Option<bool>,
    pub body: Option<Word>,
    /// Which here-document of the parser fills `content`, `heredoc_quoted` and `body` (the
    /// original mutates the shared object when the lexer reaches the body).
    pub(crate) heredoc_slot: Option<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Command {
    pub pos: usize,
    pub end: usize,
    pub name: Option<Word>,
    pub prefix: Vec<AssignmentPrefix>,
    pub suffix: Vec<Word>,
    pub redirects: Vec<Redirect>,
}

/// `operators` are `|` or `|&`.
#[derive(Debug, Clone, PartialEq)]
pub struct Pipeline {
    pub pos: usize,
    pub end: usize,
    pub commands: Vec<Node>,
    pub negated: Option<bool>,
    pub operators: Vec<String>,
    pub time: Option<bool>,
}

/// `operators` are `&&` or `||`.
#[derive(Debug, Clone, PartialEq)]
pub struct AndOr {
    pub pos: usize,
    pub end: usize,
    pub commands: Vec<Node>,
    pub operators: Vec<String>,
}

/// `else` is a `CompoundList` or an `If` (an `elif`).
#[derive(Debug, Clone, PartialEq)]
pub struct If {
    pub pos: usize,
    pub end: usize,
    pub clause: CompoundList,
    pub then: CompoundList,
    pub else_: Option<Box<Node>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct For {
    pub pos: usize,
    pub end: usize,
    pub name: Word,
    pub wordlist: Vec<Word>,
    pub body: CompoundList,
}

/// `kind` is `while` or `until`.
#[derive(Debug, Clone, PartialEq)]
pub struct While {
    pub pos: usize,
    pub end: usize,
    pub kind: String,
    pub clause: CompoundList,
    pub body: CompoundList,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Function {
    pub pos: usize,
    pub end: usize,
    pub name: Word,
    pub body: Box<Node>,
    pub redirects: Vec<Redirect>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Subshell {
    pub pos: usize,
    pub end: usize,
    pub body: CompoundList,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BraceGroup {
    pub pos: usize,
    pub end: usize,
    pub body: CompoundList,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompoundList {
    pub pos: usize,
    pub end: usize,
    pub commands: Vec<Statement>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Case {
    pub pos: usize,
    pub end: usize,
    pub word: Word,
    pub items: Vec<CaseItem>,
}

/// `terminator` is `;;`, `;&` or `;;&`.
#[derive(Debug, Clone, PartialEq)]
pub struct CaseItem {
    pub pos: usize,
    pub end: usize,
    pub pattern: Vec<Word>,
    pub body: CompoundList,
    pub terminator: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Select {
    pub pos: usize,
    pub end: usize,
    pub name: Word,
    pub wordlist: Vec<Word>,
    pub body: CompoundList,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Coproc {
    pub pos: usize,
    pub end: usize,
    pub name: Option<Word>,
    pub body: Box<Node>,
    pub redirects: Vec<Redirect>,
}

/// `unresolved`: an expression could not be computed (the original's getter throws or never
/// returns); the expressions are then `None`.
#[derive(Debug, Clone, PartialEq)]
pub struct ArithmeticFor {
    pub pos: usize,
    pub end: usize,
    pub body: CompoundList,
    pub initialize: Option<ArithmeticExpression>,
    pub test: Option<ArithmeticExpression>,
    pub update: Option<ArithmeticExpression>,
    pub unresolved: bool,
}

/// An expression of `[[ ... ]]`.
#[derive(Debug, Clone, PartialEq)]
pub enum TestExpression {
    Unary {
        pos: usize,
        end: usize,
        operator: String,
        operand: Word,
    },
    Binary {
        pos: usize,
        end: usize,
        operator: String,
        left: Word,
        right: Word,
    },
    /// `operator` is `&&` or `||`.
    Logical {
        pos: usize,
        end: usize,
        operator: String,
        left: Box<TestExpression>,
        right: Box<TestExpression>,
    },
    Not {
        pos: usize,
        end: usize,
        operand: Box<TestExpression>,
    },
    Group {
        pos: usize,
        end: usize,
        expression: Box<TestExpression>,
    },
}

impl TestExpression {
    /// Start offset.
    pub fn pos(&self) -> usize {
        match self {
            TestExpression::Unary { pos, .. }
            | TestExpression::Binary { pos, .. }
            | TestExpression::Logical { pos, .. }
            | TestExpression::Not { pos, .. }
            | TestExpression::Group { pos, .. } => *pos,
        }
    }

    /// End offset.
    pub fn end(&self) -> usize {
        match self {
            TestExpression::Unary { end, .. }
            | TestExpression::Binary { end, .. }
            | TestExpression::Logical { end, .. }
            | TestExpression::Not { end, .. }
            | TestExpression::Group { end, .. } => *end,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TestCommand {
    pub pos: usize,
    pub end: usize,
    pub expression: TestExpression,
}

/// `unresolved`: as for `ArithmeticFor`.
#[derive(Debug, Clone, PartialEq)]
pub struct ArithmeticCommand {
    pub pos: usize,
    pub end: usize,
    pub expression: Option<ArithmeticExpression>,
    pub body: String,
    pub unresolved: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Statement {
    pub pos: usize,
    pub end: usize,
    pub command: Box<Node>,
    pub background: Option<bool>,
    pub redirects: Vec<Redirect>,
}

/// A node of the command structure.
#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    Command(Command),
    Pipeline(Pipeline),
    AndOr(AndOr),
    If(If),
    For(For),
    ArithmeticFor(ArithmeticFor),
    Select(Select),
    While(While),
    Function(Function),
    Subshell(Subshell),
    BraceGroup(BraceGroup),
    CompoundList(CompoundList),
    Case(Case),
    Coproc(Coproc),
    TestCommand(TestCommand),
    ArithmeticCommand(ArithmeticCommand),
    Statement(Statement),
}

impl Node {
    /// The node's `type`.
    pub fn type_name(&self) -> &'static str {
        match self {
            Node::Command(_) => "Command",
            Node::Pipeline(_) => "Pipeline",
            Node::AndOr(_) => "AndOr",
            Node::If(_) => "If",
            Node::For(_) => "For",
            Node::ArithmeticFor(_) => "ArithmeticFor",
            Node::Select(_) => "Select",
            Node::While(_) => "While",
            Node::Function(_) => "Function",
            Node::Subshell(_) => "Subshell",
            Node::BraceGroup(_) => "BraceGroup",
            Node::CompoundList(_) => "CompoundList",
            Node::Case(_) => "Case",
            Node::Coproc(_) => "Coproc",
            Node::TestCommand(_) => "TestCommand",
            Node::ArithmeticCommand(_) => "ArithmeticCommand",
            Node::Statement(_) => "Statement",
        }
    }

    /// Start offset.
    pub fn pos(&self) -> usize {
        match self {
            Node::Command(n) => n.pos,
            Node::Pipeline(n) => n.pos,
            Node::AndOr(n) => n.pos,
            Node::If(n) => n.pos,
            Node::For(n) => n.pos,
            Node::ArithmeticFor(n) => n.pos,
            Node::Select(n) => n.pos,
            Node::While(n) => n.pos,
            Node::Function(n) => n.pos,
            Node::Subshell(n) => n.pos,
            Node::BraceGroup(n) => n.pos,
            Node::CompoundList(n) => n.pos,
            Node::Case(n) => n.pos,
            Node::Coproc(n) => n.pos,
            Node::TestCommand(n) => n.pos,
            Node::ArithmeticCommand(n) => n.pos,
            Node::Statement(n) => n.pos,
        }
    }

    /// End offset.
    pub fn end(&self) -> usize {
        match self {
            Node::Command(n) => n.end,
            Node::Pipeline(n) => n.end,
            Node::AndOr(n) => n.end,
            Node::If(n) => n.end,
            Node::For(n) => n.end,
            Node::ArithmeticFor(n) => n.end,
            Node::Select(n) => n.end,
            Node::While(n) => n.end,
            Node::Function(n) => n.end,
            Node::Subshell(n) => n.end,
            Node::BraceGroup(n) => n.end,
            Node::CompoundList(n) => n.end,
            Node::Case(n) => n.end,
            Node::Coproc(n) => n.end,
            Node::TestCommand(n) => n.end,
            Node::ArithmeticCommand(n) => n.end,
            Node::Statement(n) => n.end,
        }
    }
}

/// A parse error (the parser goes on after one).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub message: String,
    pub pos: usize,
}

/// The parsed command line. `errors` is `None` when there are none.
#[derive(Debug, Clone, PartialEq)]
pub struct Script {
    pub pos: usize,
    pub end: usize,
    pub shebang: Option<String>,
    pub commands: Vec<Statement>,
    pub errors: Option<Vec<ParseError>>,
    /// Not in the original: where the list stopped when a token remains that it cannot go on
    /// with (`fi`, `}`, `)`, `toString` in command position, ...). The original drops the rest
    /// of the input there without an error; `ls; valueOf; rm -rf x` parses to `ls` alone.
    pub unparsed_rest: Option<usize>,
}

// ---- unresolved items (where the original throws or never returns when it reads them) ----

fn any_word(words: &[Word]) -> bool {
    words.iter().any(Word::has_unresolved)
}

fn any_redirect(redirects: &[Redirect]) -> bool {
    redirects.iter().any(Redirect::has_unresolved)
}

fn any_statement(statements: &[Statement]) -> bool {
    statements.iter().any(Statement::has_unresolved)
}

fn script_unresolved(script: &Option<Box<Script>>) -> bool {
    script.as_ref().is_none_or(|script| script.has_unresolved())
}

impl Word {
    /// The word, or a word or script inside it, is unresolved.
    pub fn has_unresolved(&self) -> bool {
        self.unresolved
            || self
                .parts
                .as_ref()
                .is_some_and(|parts| parts.iter().any(WordPart::has_unresolved))
    }
}

impl WordPart {
    /// A word or script inside the part is unresolved.
    pub fn has_unresolved(&self) -> bool {
        match self {
            WordPart::DoubleQuoted { parts, .. } | WordPart::LocaleString { parts, .. } => {
                parts.iter().any(WordPart::has_unresolved)
            }
            WordPart::ParameterExpansion(part) => {
                part.operand.as_ref().is_some_and(Word::has_unresolved)
                    || part.slice.as_ref().is_some_and(|slice| {
                        slice.offset.has_unresolved()
                            || slice.length.as_ref().is_some_and(Word::has_unresolved)
                    })
                    || part.replace.as_ref().is_some_and(|replace| {
                        replace.pattern.has_unresolved() || replace.replacement.has_unresolved()
                    })
            }
            WordPart::CommandExpansion { script, .. }
            | WordPart::ProcessSubstitution { script, .. } => script_unresolved(script),
            WordPart::ArithmeticExpansion { expression, .. } => expression
                .as_ref()
                .is_some_and(|expression| expression.has_unresolved()),
            WordPart::Literal { .. }
            | WordPart::SingleQuoted { .. }
            | WordPart::AnsiCQuoted { .. }
            | WordPart::SimpleExpansion { .. }
            | WordPart::ExtendedGlob { .. }
            | WordPart::BraceExpansion { .. } => false,
        }
    }
}

impl ArithmeticExpression {
    /// A script inside the expression is unresolved.
    pub fn has_unresolved(&self) -> bool {
        match self {
            ArithmeticExpression::Binary { left, right, .. } => {
                left.has_unresolved() || right.has_unresolved()
            }
            ArithmeticExpression::Unary { operand, .. } => operand.has_unresolved(),
            ArithmeticExpression::Ternary {
                test,
                consequent,
                alternate,
                ..
            } => test.has_unresolved() || consequent.has_unresolved() || alternate.has_unresolved(),
            ArithmeticExpression::Group { expression, .. } => expression.has_unresolved(),
            ArithmeticExpression::Word { .. } => false,
            ArithmeticExpression::CommandExpansion { script, .. } => script_unresolved(script),
        }
    }
}

impl Redirect {
    /// The target or the body is unresolved.
    pub fn has_unresolved(&self) -> bool {
        self.target.as_ref().is_some_and(Word::has_unresolved)
            || self.body.as_ref().is_some_and(Word::has_unresolved)
    }
}

impl AssignmentPrefix {
    /// The value or an element is unresolved.
    pub fn has_unresolved(&self) -> bool {
        self.value.as_ref().is_some_and(Word::has_unresolved)
            || self.array.as_ref().is_some_and(|array| any_word(array))
    }
}

impl Statement {
    /// Something in the statement is unresolved.
    pub fn has_unresolved(&self) -> bool {
        self.command.has_unresolved() || any_redirect(&self.redirects)
    }
}

impl CompoundList {
    /// Something in the list is unresolved.
    pub fn has_unresolved(&self) -> bool {
        any_statement(&self.commands)
    }
}

impl TestExpression {
    /// A word of the expression is unresolved.
    pub fn has_unresolved(&self) -> bool {
        match self {
            TestExpression::Unary { operand, .. } => operand.has_unresolved(),
            TestExpression::Binary { left, right, .. } => {
                left.has_unresolved() || right.has_unresolved()
            }
            TestExpression::Logical { left, right, .. } => {
                left.has_unresolved() || right.has_unresolved()
            }
            TestExpression::Not { operand, .. } => operand.has_unresolved(),
            TestExpression::Group { expression, .. } => expression.has_unresolved(),
        }
    }
}

fn arithmetic_unresolved(expression: &Option<ArithmeticExpression>) -> bool {
    expression
        .as_ref()
        .is_some_and(ArithmeticExpression::has_unresolved)
}

impl Node {
    /// Something in the node is unresolved.
    pub fn has_unresolved(&self) -> bool {
        match self {
            Node::Command(n) => {
                n.name.as_ref().is_some_and(Word::has_unresolved)
                    || n.prefix.iter().any(AssignmentPrefix::has_unresolved)
                    || any_word(&n.suffix)
                    || any_redirect(&n.redirects)
            }
            Node::Pipeline(n) => n.commands.iter().any(Node::has_unresolved),
            Node::AndOr(n) => n.commands.iter().any(Node::has_unresolved),
            Node::If(n) => {
                n.clause.has_unresolved()
                    || n.then.has_unresolved()
                    || n.else_.as_ref().is_some_and(|node| node.has_unresolved())
            }
            Node::For(n) => {
                n.name.has_unresolved() || any_word(&n.wordlist) || n.body.has_unresolved()
            }
            Node::ArithmeticFor(n) => {
                n.unresolved
                    || n.body.has_unresolved()
                    || arithmetic_unresolved(&n.initialize)
                    || arithmetic_unresolved(&n.test)
                    || arithmetic_unresolved(&n.update)
            }
            Node::Select(n) => {
                n.name.has_unresolved() || any_word(&n.wordlist) || n.body.has_unresolved()
            }
            Node::While(n) => n.clause.has_unresolved() || n.body.has_unresolved(),
            Node::Function(n) => {
                n.name.has_unresolved() || n.body.has_unresolved() || any_redirect(&n.redirects)
            }
            Node::Subshell(n) => n.body.has_unresolved(),
            Node::BraceGroup(n) => n.body.has_unresolved(),
            Node::CompoundList(n) => n.has_unresolved(),
            Node::Case(n) => {
                n.word.has_unresolved()
                    || n.items
                        .iter()
                        .any(|item| any_word(&item.pattern) || item.body.has_unresolved())
            }
            Node::Coproc(n) => {
                n.name.as_ref().is_some_and(Word::has_unresolved)
                    || n.body.has_unresolved()
                    || any_redirect(&n.redirects)
            }
            Node::TestCommand(n) => n.expression.has_unresolved(),
            Node::ArithmeticCommand(n) => n.unresolved || arithmetic_unresolved(&n.expression),
            Node::Statement(n) => n.has_unresolved(),
        }
    }
}

impl Script {
    /// Something in the script is unresolved: the original throws or never returns when it
    /// reads the whole tree (as `JSON.stringify` does).
    pub fn has_unresolved(&self) -> bool {
        any_statement(&self.commands)
    }
}

// ---- JSON.stringify ----

struct Obj(Map<String, Value>);

impl Obj {
    fn new(type_name: &str) -> Obj {
        let mut map = Map::new();
        map.insert("type".to_string(), Value::from(type_name));
        Obj(map)
    }

    fn bare() -> Obj {
        Obj(Map::new())
    }

    fn set(mut self, key: &str, value: Value) -> Obj {
        self.0.insert(key.to_string(), value);
        self
    }

    fn opt(self, key: &str, value: Option<Value>) -> Obj {
        match value {
            Some(value) => self.set(key, value),
            None => self,
        }
    }

    fn span(self, pos: usize, end: usize) -> Obj {
        self.set("pos", Value::from(pos))
            .set("end", Value::from(end))
    }

    fn done(self) -> Value {
        Value::Object(self.0)
    }
}

fn s(text: &str) -> Value {
    Value::from(text)
}

fn list<T>(items: &[T], f: impl Fn(&T) -> Value) -> Value {
    Value::Array(items.iter().map(f).collect())
}

/// A JavaScript number as `JSON.stringify` prints it (integers without a fraction).
fn number(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() < 9_007_199_254_740_992.0 {
        Value::from(value as i64)
    } else {
        serde_json::Number::from_f64(value).map_or(Value::Null, Value::Number)
    }
}

impl Word {
    /// `WordImpl.toJSON`: `text`, `pos`, `end`, `parts`, `value`.
    pub fn to_json(&self) -> Value {
        Obj::bare()
            .set("text", s(&self.text))
            .span(self.pos, self.end)
            .opt(
                "parts",
                self.parts
                    .as_ref()
                    .map(|parts| list(parts, WordPart::to_json)),
            )
            .set("value", s(&self.value))
            .done()
    }
}

impl WordPart {
    /// The part as the original prints it.
    pub fn to_json(&self) -> Value {
        let o = Obj::new(self.type_name());
        match self {
            WordPart::Literal { value, text } | WordPart::SingleQuoted { value, text } => {
                o.set("value", s(value)).set("text", s(text))
            }
            WordPart::DoubleQuoted { text, parts } | WordPart::LocaleString { text, parts } => o
                .set("text", s(text))
                .set("parts", list(parts, WordPart::to_json)),
            WordPart::AnsiCQuoted { text, value } => o.set("text", s(text)).set("value", s(value)),
            WordPart::SimpleExpansion { text } | WordPart::BraceExpansion { text } => {
                o.set("text", s(text))
            }
            WordPart::ParameterExpansion(part) => o
                .set("text", s(&part.text))
                .set("parameter", s(&part.parameter))
                .opt("index", part.index.as_deref().map(s))
                .opt("indirect", part.indirect.map(Value::from))
                .opt("length", part.length.map(Value::from))
                .opt("operator", part.operator.as_deref().map(s))
                .opt("operand", part.operand.as_ref().map(Word::to_json))
                .opt(
                    "slice",
                    part.slice.as_ref().map(|slice| {
                        Obj::bare()
                            .set("offset", slice.offset.to_json())
                            .opt("length", slice.length.as_ref().map(Word::to_json))
                            .done()
                    }),
                )
                .opt(
                    "replace",
                    part.replace.as_ref().map(|replace| {
                        Obj::bare()
                            .set("pattern", replace.pattern.to_json())
                            .set("replacement", replace.replacement.to_json())
                            .done()
                    }),
                ),
            WordPart::CommandExpansion { text, script } => o
                .set("text", s(text))
                .opt("script", script.as_ref().map(|script| script.to_json())),
            WordPart::ArithmeticExpansion { text, expression } => o.set("text", s(text)).opt(
                "expression",
                expression.as_ref().map(|expression| expression.to_json()),
            ),
            WordPart::ProcessSubstitution {
                text,
                operator,
                script,
            } => o
                .set("text", s(text))
                .set("operator", s(operator))
                .opt("script", script.as_ref().map(|script| script.to_json())),
            WordPart::ExtendedGlob {
                text,
                operator,
                pattern,
            } => o
                .set("text", s(text))
                .set("operator", s(operator))
                .set("pattern", s(pattern)),
        }
        .done()
    }
}

impl ArithmeticExpression {
    /// The expression as the original prints it.
    pub fn to_json(&self) -> Value {
        match self {
            ArithmeticExpression::Binary {
                pos,
                end,
                operator,
                left,
                right,
            } => Obj::new("ArithmeticBinary")
                .span(*pos, *end)
                .set("operator", s(operator))
                .set("left", left.to_json())
                .set("right", right.to_json()),
            ArithmeticExpression::Unary {
                pos,
                end,
                operator,
                operand,
                prefix,
            } => Obj::new("ArithmeticUnary")
                .span(*pos, *end)
                .set("operator", s(operator))
                .set("operand", operand.to_json())
                .set("prefix", Value::from(*prefix)),
            ArithmeticExpression::Ternary {
                pos,
                end,
                test,
                consequent,
                alternate,
            } => Obj::new("ArithmeticTernary")
                .span(*pos, *end)
                .set("test", test.to_json())
                .set("consequent", consequent.to_json())
                .set("alternate", alternate.to_json()),
            ArithmeticExpression::Group {
                pos,
                end,
                expression,
            } => Obj::new("ArithmeticGroup")
                .span(*pos, *end)
                .set("expression", expression.to_json()),
            ArithmeticExpression::Word { pos, end, value } => Obj::new("ArithmeticWord")
                .span(*pos, *end)
                .set("value", s(value)),
            ArithmeticExpression::CommandExpansion {
                pos,
                end,
                text,
                inner,
                script,
            } => Obj::new("ArithmeticCommandExpansion")
                .span(*pos, *end)
                .set("text", s(text))
                .opt("inner", inner.as_deref().map(s))
                .opt("script", script.as_ref().map(|script| script.to_json())),
        }
        .done()
    }
}

impl AssignmentPrefix {
    /// The assignment as the original prints it.
    pub fn to_json(&self) -> Value {
        Obj::new("Assignment")
            .span(self.pos, self.end)
            .set("text", s(&self.text))
            .opt("name", self.name.as_deref().map(s))
            .opt("value", self.value.as_ref().map(Word::to_json))
            .opt("append", self.append.map(Value::from))
            .opt("index", self.index.as_deref().map(s))
            .opt(
                "array",
                self.array.as_ref().map(|array| list(array, Word::to_json)),
            )
            .done()
    }
}

impl Redirect {
    /// The redirection as the original prints it.
    pub fn to_json(&self) -> Value {
        Obj::bare()
            .span(self.pos, self.end)
            .set("operator", s(&self.operator))
            .opt("target", self.target.as_ref().map(Word::to_json))
            .opt("fileDescriptor", self.file_descriptor.map(number))
            .opt("variableName", self.variable_name.as_deref().map(s))
            .opt("content", self.content.as_deref().map(s))
            .opt("heredocQuoted", self.heredoc_quoted.map(Value::from))
            .opt("body", self.body.as_ref().map(Word::to_json))
            .done()
    }
}

fn redirects(items: &[Redirect]) -> Value {
    list(items, Redirect::to_json)
}

fn words(items: &[Word]) -> Value {
    list(items, Word::to_json)
}

fn strings(items: &[String]) -> Value {
    list(items, |item| s(item))
}

impl CompoundList {
    /// The list as the original prints it.
    pub fn to_json(&self) -> Value {
        Obj::new("CompoundList")
            .span(self.pos, self.end)
            .set("commands", list(&self.commands, Statement::to_json))
            .done()
    }
}

impl Statement {
    /// The statement as the original prints it.
    pub fn to_json(&self) -> Value {
        Obj::new("Statement")
            .span(self.pos, self.end)
            .set("command", self.command.to_json())
            .opt("background", self.background.map(Value::from))
            .set("redirects", redirects(&self.redirects))
            .done()
    }
}

impl TestExpression {
    /// The expression as the original prints it.
    pub fn to_json(&self) -> Value {
        match self {
            TestExpression::Unary {
                pos,
                end,
                operator,
                operand,
            } => Obj::new("TestUnary")
                .span(*pos, *end)
                .set("operator", s(operator))
                .set("operand", operand.to_json()),
            TestExpression::Binary {
                pos,
                end,
                operator,
                left,
                right,
            } => Obj::new("TestBinary")
                .span(*pos, *end)
                .set("operator", s(operator))
                .set("left", left.to_json())
                .set("right", right.to_json()),
            TestExpression::Logical {
                pos,
                end,
                operator,
                left,
                right,
            } => Obj::new("TestLogical")
                .span(*pos, *end)
                .set("operator", s(operator))
                .set("left", left.to_json())
                .set("right", right.to_json()),
            TestExpression::Not { pos, end, operand } => Obj::new("TestNot")
                .span(*pos, *end)
                .set("operand", operand.to_json()),
            TestExpression::Group {
                pos,
                end,
                expression,
            } => Obj::new("TestGroup")
                .span(*pos, *end)
                .set("expression", expression.to_json()),
        }
        .done()
    }
}

impl Node {
    /// The node as the original prints it.
    pub fn to_json(&self) -> Value {
        let o = Obj::new(self.type_name()).span(self.pos(), self.end());
        match self {
            Node::Command(n) => o
                .opt("name", n.name.as_ref().map(Word::to_json))
                .set("prefix", list(&n.prefix, AssignmentPrefix::to_json))
                .set("suffix", words(&n.suffix))
                .set("redirects", redirects(&n.redirects)),
            Node::Pipeline(n) => o
                .set("commands", list(&n.commands, Node::to_json))
                .opt("negated", n.negated.map(Value::from))
                .set("operators", strings(&n.operators))
                .opt("time", n.time.map(Value::from)),
            Node::AndOr(n) => o
                .set("commands", list(&n.commands, Node::to_json))
                .set("operators", strings(&n.operators)),
            Node::If(n) => o
                .set("clause", n.clause.to_json())
                .set("then", n.then.to_json())
                .opt("else", n.else_.as_ref().map(|node| node.to_json())),
            Node::For(n) => o
                .set("name", n.name.to_json())
                .set("wordlist", words(&n.wordlist))
                .set("body", n.body.to_json()),
            Node::ArithmeticFor(n) => o
                .set("body", n.body.to_json())
                .opt("initialize", n.initialize.as_ref().map(|x| x.to_json()))
                .opt("test", n.test.as_ref().map(|x| x.to_json()))
                .opt("update", n.update.as_ref().map(|x| x.to_json())),
            Node::Select(n) => o
                .set("name", n.name.to_json())
                .set("wordlist", words(&n.wordlist))
                .set("body", n.body.to_json()),
            Node::While(n) => o
                .set("kind", s(&n.kind))
                .set("clause", n.clause.to_json())
                .set("body", n.body.to_json()),
            Node::Function(n) => o
                .set("name", n.name.to_json())
                .set("body", n.body.to_json())
                .set("redirects", redirects(&n.redirects)),
            Node::Subshell(n) => o.set("body", n.body.to_json()),
            Node::BraceGroup(n) => o.set("body", n.body.to_json()),
            Node::CompoundList(n) => o.set("commands", list(&n.commands, Statement::to_json)),
            Node::Case(n) => o.set("word", n.word.to_json()).set(
                "items",
                list(&n.items, |item| {
                    Obj::new("CaseItem")
                        .span(item.pos, item.end)
                        .set("pattern", words(&item.pattern))
                        .set("body", item.body.to_json())
                        .opt("terminator", item.terminator.as_deref().map(s))
                        .done()
                }),
            ),
            Node::Coproc(n) => o
                .opt("name", n.name.as_ref().map(Word::to_json))
                .set("body", n.body.to_json())
                .set("redirects", redirects(&n.redirects)),
            Node::TestCommand(n) => o.set("expression", n.expression.to_json()),
            Node::ArithmeticCommand(n) => o
                .set("body", s(&n.body))
                .opt("expression", n.expression.as_ref().map(|x| x.to_json())),
            Node::Statement(n) => o
                .set("command", n.command.to_json())
                .opt("background", n.background.map(Value::from))
                .set("redirects", redirects(&n.redirects)),
        }
        .done()
    }
}

impl Script {
    /// The script as the original prints it (`type`, `pos`, `end`, `shebang`, `commands`,
    /// `errors`).
    pub fn to_json(&self) -> Value {
        Obj::new("Script")
            .span(self.pos, self.end)
            .opt("shebang", self.shebang.as_deref().map(s))
            .set("commands", list(&self.commands, Statement::to_json))
            .opt(
                "errors",
                self.errors.as_ref().map(|errors| {
                    list(errors, |error| {
                        Obj::bare()
                            .set("message", s(&error.message))
                            .set("pos", Value::from(error.pos))
                            .done()
                    })
                }),
            )
            .done()
    }
}
