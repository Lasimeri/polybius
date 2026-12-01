//! Port of `unbash` 4.0.1 `dist/parser.js`: the recursive-descent parser over the lexer.
//!
//! `parse` returns the same tree as the original (proven by the differential table in the
//! tests: the tree printed as JSON on both sides), with these differences:
//! - `ArithmeticCommand.expression` and `ArithmeticFor.initialize/test/update` are computed when
//!   the node is built (getters in the original; the computation reads only the source).
//! - Nesting (compound commands, substitutions, test and arithmetic expressions, quotes inside
//!   substitutions) is limited to `MAX_NESTING` levels. JavaScript runs out of stack at some
//!   depth and throws; here `parse` returns `ParseFailure`. It also returns `ParseFailure` where
//!   the original never returns (`$'...\` with the backslash last, see `lexer.rs`).
//! - Here-document bodies are applied to their redirects when the parse has finished (the
//!   original mutates the shared redirect object when the lexer reaches the body; nothing reads
//!   it in between).

use std::cell::Cell;
use std::fmt;

use super::arithmetic::{offset_arith, parse_arithmetic_in, resolve_command_expansions};
use super::chars::{
    CH_BANG, CH_HASH, CH_LBRACKET, CH_LPAREN, CH_NL, CH_PLUS, CH_RBRACKET, CH_RPAREN,
};
use super::lexer::{HereDocFill, LexContext, Lexer, Token, TokenValue, slice16, string};
use super::parts::{compute_word_parts, resolved_word};
use super::types::*;

/// How deep the parser recurses before it gives up (see the module text). Each nested script,
/// compound command, test or arithmetic operator level and parameter-expansion operand is one
/// level. Measured in a debug build (test `the_nesting_limit_fits_in_a_one_mebibyte_stack`):
/// at most about 0.8 MiB of stack at the limit, the worst construct being nested `if`.
pub const MAX_NESTING: u32 = 48;

/// The command line could not be parsed: nested deeper than `MAX_NESTING`, or a construct on
/// which the original parser never returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParseFailure;

impl fmt::Display for ParseFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the command line cannot be parsed")
    }
}

impl std::error::Error for ParseFailure {}

/// State shared by every parser and lexer of one `parse` call: the recursion depth and whether
/// the parse has failed (from then on every lexer reports the end of its input).
#[derive(Debug, Default)]
pub struct ParseCtx {
    depth: Cell<u32>,
    failed: Cell<bool>,
    #[cfg(test)]
    lowest_stack: Cell<usize>,
}

impl ParseCtx {
    pub fn new() -> ParseCtx {
        ParseCtx::default()
    }

    /// One level deeper; `false` (and the parse fails) past `MAX_NESTING`.
    pub(crate) fn enter(&self) -> bool {
        #[cfg(test)]
        {
            let marker = 0u8;
            let here = std::ptr::addr_of!(marker) as usize;
            if self.lowest_stack.get() == 0 || here < self.lowest_stack.get() {
                self.lowest_stack.set(here);
            }
        }
        if self.failed.get() {
            return false;
        }
        if self.depth.get() >= MAX_NESTING {
            self.failed.set(true);
            return false;
        }
        self.depth.set(self.depth.get() + 1);
        true
    }

    pub(crate) fn leave(&self) {
        self.depth.set(self.depth.get().saturating_sub(1));
    }

    /// A context for a computation the original performs lazily (the parts of a word, the
    /// expression of `((...))`): it starts at this depth, and its failure stays its own.
    pub(crate) fn child(&self) -> ParseCtx {
        ParseCtx {
            depth: Cell::new(self.depth.get()),
            failed: Cell::new(false),
            #[cfg(test)]
            lowest_stack: Cell::new(self.lowest_stack.get()),
        }
    }

    #[cfg(test)]
    pub(crate) fn note_stack(&self, child: &ParseCtx) {
        let lowest = child.lowest_stack.get();
        if lowest != 0 && (self.lowest_stack.get() == 0 || lowest < self.lowest_stack.get()) {
            self.lowest_stack.set(lowest);
        }
    }

    pub(crate) fn fail(&self) {
        self.failed.set(true);
    }

    pub(crate) fn failed(&self) -> bool {
        self.failed.get()
    }
}

/// `parse(source)`: the syntax tree of a command line.
pub fn parse(source: &str) -> Result<Script, ParseFailure> {
    let units: Vec<u16> = source.encode_utf16().collect();
    parse_utf16(&units)
}

/// `parse` over UTF-16 code units.
pub fn parse_utf16(units: &[u16]) -> Result<Script, ParseFailure> {
    let ctx = ParseCtx::new();
    let script = parse_region_in(units, 0, units.len(), &ctx);
    match script {
        Some(script) if !ctx.failed() => Ok(script),
        _ => Err(ParseFailure),
    }
}

/// `parseRegion(source, start, end)`: the window `[start, end)` (UTF-16 offsets) parsed in
/// place, so every position indexes `source`.
pub fn parse_region(source: &str, start: usize, end: usize) -> Result<Script, ParseFailure> {
    let units: Vec<u16> = source.encode_utf16().collect();
    let ctx = ParseCtx::new();
    match parse_region_in(&units, start, end, &ctx) {
        Some(script) if !ctx.failed() => Ok(script),
        _ => Err(ParseFailure),
    }
}

pub(crate) fn parse_region_in(
    src: &[u16],
    start: usize,
    end: usize,
    ctx: &ParseCtx,
) -> Option<Script> {
    if !ctx.enter() {
        return None;
    }
    let script = Parser::new(src, start, end, ctx).run();
    ctx.leave();
    Some(script)
}

/// `parse(text)` of a text that is not a window of the source (positions are relative to it).
pub(crate) fn parse_detached(src: &[u16], ctx: &ParseCtx) -> Option<Script> {
    parse_region_in(src, 0, src.len(), ctx)
}

fn is_list_terminator(t: Token) -> bool {
    matches!(
        t,
        Token::Eof
            | Token::RParen
            | Token::RBrace
            | Token::Then
            | Token::Else
            | Token::Elif
            | Token::Fi
            | Token::Do
            | Token::Done
            | Token::Esac
            | Token::DoubleSemi
            | Token::SemiAmp
            | Token::DoubleSemiAmp
    )
}

fn is_command_start(t: Token) -> bool {
    matches!(
        t,
        Token::Word
            | Token::Assignment
            | Token::Bang
            | Token::LParen
            | Token::LBrace
            | Token::DblLBracket
            | Token::If
            | Token::For
            | Token::While
            | Token::Until
            | Token::Case
            | Token::Function
            | Token::Select
            | Token::ArithCmd
            | Token::Coproc
            | Token::Redirect
    )
}

const UNARY_TEST_OPS: [&str; 25] = [
    "-a", "-b", "-c", "-d", "-e", "-f", "-g", "-h", "-k", "-p", "-r", "-s", "-t", "-u", "-v", "-w",
    "-x", "-z", "-n", "-N", "-S", "-L", "-G", "-O", "-R",
];

const BINARY_TEST_OPS: [&str; 15] = [
    "==", "!=", "=~", "=", "-eq", "-ne", "-lt", "-le", "-gt", "-ge", "-nt", "-ot", "-ef", "<", ">",
];

const REDIRECT_OPS: [&str; 12] = [
    ">", ">>", "<", "<<", "<<-", "<<<", "<>", "<&", ">&", ">|", "&>", "&>>",
];

fn units_eq(units: &[u16], text: &str) -> bool {
    units.iter().copied().eq(text.encode_utf16())
}

fn index_of(s: &[u16], needle: u16, from: usize) -> Option<usize> {
    s.get(from..)?
        .iter()
        .position(|&c| c == needle)
        .map(|i| i + from)
}

/// The last redirect's end, else `fallback`.
fn end_of(redirects: &[Redirect], fallback: usize) -> usize {
    redirects.last().map_or(fallback, |redirect| redirect.end)
}

struct Parser<'s> {
    tok: Lexer<'s>,
    source: &'s [u16],
    start: usize,
    end: usize,
    errors: Vec<ParseError>,
    redirects: Vec<Redirect>,
    ctx: &'s ParseCtx,
    here_doc_slots: usize,
}

impl<'s> Parser<'s> {
    fn new(source: &'s [u16], start: usize, end: usize, ctx: &'s ParseCtx) -> Parser<'s> {
        Parser {
            tok: Lexer::new(source, start, end, ctx),
            source,
            start,
            end,
            errors: Vec::new(),
            redirects: Vec::new(),
            ctx,
            here_doc_slots: 0,
        }
    }

    fn run(mut self) -> Script {
        let start = self.start;
        let shebang = if start == 0
            && self.source.first() == Some(&CH_HASH)
            && self.source.get(1) == Some(&CH_BANG)
        {
            Some(match index_of(self.source, CH_NL, 0) {
                None => string(self.source),
                Some(nl) => string(&self.source[..nl]),
            })
        } else {
            None
        };
        let mut commands = self.list();
        let lexer_errors = self.tok.take_errors();
        self.errors.extend(lexer_errors);
        let fills = self.tok.take_here_doc_fills();
        if !fills.is_empty() {
            for statement in &mut commands {
                patch_statement(statement, &fills);
            }
        }
        // The token that ended the list is already peeked: reading it changes nothing above.
        let rest = self.tok.peek(LexContext::Normal);
        let unparsed_rest = (rest.token != Token::Eof).then_some(rest.pos);
        Script {
            pos: start,
            end: self.end,
            shebang,
            commands,
            errors: (!self.errors.is_empty()).then_some(self.errors),
            unparsed_rest,
        }
    }

    fn error(&mut self, message: &str, pos: usize) {
        self.errors.push(ParseError {
            message: message.to_string(),
            pos,
        });
    }

    fn error_here(&mut self, message: &str) {
        let pos = self.tok.get_pos();
        self.error(message, pos);
    }

    fn peek_token(&mut self, ctx: LexContext) -> Token {
        self.tok.peek(ctx).token
    }

    fn next_tok(&mut self, ctx: LexContext) -> TokenValue {
        self.tok.next(ctx).clone()
    }

    fn skip_semi(&mut self) {
        if self.peek_token(LexContext::Normal) == Token::Semi {
            self.tok.next(LexContext::Normal);
        }
    }

    fn accept(&mut self, token: Token, ctx: LexContext) -> bool {
        if self.peek_token(ctx) == token {
            self.tok.next(ctx);
            return true;
        }
        false
    }

    fn accept_end(&mut self, token: Token, ctx: LexContext) -> Option<usize> {
        if self.peek_token(ctx) == token {
            return Some(self.tok.next(ctx).end);
        }
        None
    }

    fn skip_newlines(&mut self, ctx: LexContext) {
        while self.peek_token(ctx) == Token::Newline {
            self.tok.next(ctx);
        }
    }

    fn make_statement(command: Node, redirects: Vec<Redirect>) -> Statement {
        let end = end_of(&redirects, command.end());
        Statement {
            pos: command.pos(),
            end,
            command: Box::new(command),
            background: None,
            redirects,
        }
    }

    /// list := and_or ((';' | '&' | NEWLINE) and_or)* [';' | '&' | NEWLINE]
    fn list(&mut self) -> Vec<Statement> {
        let mut commands: Vec<Statement> = Vec::new();
        self.skip_newlines(LexContext::CommandStart);
        let t = self.peek_token(LexContext::CommandStart);
        if is_list_terminator(t) || !is_command_start(t) {
            return commands;
        }
        if let Some(first) = self.and_or() {
            let redirects = std::mem::take(&mut self.redirects);
            commands.push(Parser::make_statement(first, redirects));
        }
        loop {
            let t = self.peek_token(LexContext::Normal);
            if t != Token::Semi && t != Token::Newline && t != Token::Amp {
                break;
            }
            let is_background = t == Token::Amp;
            let sep_end = self.tok.next(LexContext::Normal).end;
            if is_background && let Some(statement) = commands.last_mut() {
                statement.background = Some(true);
                statement.end = sep_end;
            }
            self.skip_newlines(LexContext::CommandStart);
            let t = self.peek_token(LexContext::CommandStart);
            if is_list_terminator(t) || !is_command_start(t) {
                break;
            }
            if let Some(node) = self.and_or() {
                let redirects = std::mem::take(&mut self.redirects);
                commands.push(Parser::make_statement(node, redirects));
            }
        }
        commands
    }

    /// and_or := pipeline (('&&' | '||') newlines pipeline)*
    fn and_or(&mut self) -> Option<Node> {
        let first = self.pipeline()?;
        let t = self.peek_token(LexContext::Normal);
        if t != Token::And && t != Token::Or {
            return Some(first);
        }
        let pos = first.pos();
        let wrapped_first = if self.redirects.is_empty() {
            first
        } else {
            let redirects = std::mem::take(&mut self.redirects);
            Node::Statement(Parser::make_statement(first, redirects))
        };
        let mut commands = vec![wrapped_first];
        let mut operators = Vec::new();
        loop {
            let token = self.tok.next(LexContext::Normal).token;
            operators.push(if token == Token::And { "&&" } else { "||" }.to_string());
            self.skip_newlines(LexContext::CommandStart);
            let Some(next) = self.pipeline() else {
                break;
            };
            commands.push(next);
            let t = self.peek_token(LexContext::Normal);
            if t != Token::And && t != Token::Or {
                break;
            }
        }
        let end = commands.last().map_or(pos, Node::end);
        Some(Node::AndOr(AndOr {
            pos,
            end,
            commands,
            operators,
        }))
    }

    fn wrap_compound_redirects(&mut self, node: Node) -> Node {
        let redirects = std::mem::take(&mut self.redirects);
        if redirects.is_empty() {
            return node;
        }
        Node::Statement(Parser::make_statement(node, redirects))
    }

    /// pipeline := ['time' ['-p']] ['!'] command ('|' newlines command)*
    fn pipeline(&mut self) -> Option<Node> {
        let mut time = false;
        let mut pipeline_pos = 0;
        let peeked = self.tok.peek(LexContext::CommandStart);
        if peeked.token == Token::Word && units_eq(&peeked.value, "time") {
            time = true;
            pipeline_pos = self.tok.next(LexContext::CommandStart).pos;
            let peeked = self.tok.peek(LexContext::CommandStart);
            if peeked.token == Token::Word && units_eq(&peeked.value, "-p") {
                self.tok.next(LexContext::CommandStart);
            }
        }
        let negated = self.peek_token(LexContext::CommandStart) == Token::Bang;
        if negated {
            if !time {
                pipeline_pos = self.tok.peek(LexContext::CommandStart).pos;
            }
            self.tok.next(LexContext::CommandStart);
        }
        let Some(first) = self.command() else {
            if time || negated {
                return Some(Node::Pipeline(Pipeline {
                    pos: pipeline_pos,
                    end: pipeline_pos,
                    commands: Vec::new(),
                    negated: negated.then_some(true),
                    operators: Vec::new(),
                    time: time.then_some(true),
                }));
            }
            return None;
        };
        if !time && !negated {
            pipeline_pos = first.pos();
        }
        let mut commands = vec![first];
        let mut operators = Vec::new();
        let mut first_redirects = std::mem::take(&mut self.redirects);
        while self.peek_token(LexContext::Normal) == Token::Pipe {
            if commands.len() == 1 && !first_redirects.is_empty() {
                let first = commands.remove(0);
                let redirects = std::mem::take(&mut first_redirects);
                commands.insert(0, Node::Statement(Parser::make_statement(first, redirects)));
            }
            let pipe_val = self.tok.next(LexContext::Normal).value.clone();
            operators.push(if units_eq(&pipe_val, "|&") { "|&" } else { "|" }.to_string());
            self.skip_newlines(LexContext::CommandStart);
            if let Some(command) = self.command() {
                let wrapped = self.wrap_compound_redirects(command);
                commands.push(wrapped);
            }
        }
        if commands.len() == 1 && !negated && !time {
            self.redirects = first_redirects;
            return commands.pop();
        }
        if !first_redirects.is_empty() {
            let first = commands.remove(0);
            commands.insert(
                0,
                Node::Statement(Parser::make_statement(first, first_redirects)),
            );
        }
        let end = commands.last().map_or(pipeline_pos, Node::end);
        Some(Node::Pipeline(Pipeline {
            pos: pipeline_pos,
            end,
            commands,
            negated: negated.then_some(true),
            operators,
            time: time.then_some(true),
        }))
    }

    /// command := compound_command | function_def | simple_command
    fn command(&mut self) -> Option<Node> {
        if !self.ctx.enter() {
            return None;
        }
        let node = match self.peek_token(LexContext::CommandStart) {
            Token::LParen => Some(Node::Subshell(self.subshell())),
            Token::LBrace => Some(Node::BraceGroup(self.brace_group())),
            Token::If => Some(Node::If(self.if_clause())),
            Token::For => Some(self.for_clause()),
            Token::While => Some(self.while_or_until("while")),
            Token::Until => Some(self.while_or_until("until")),
            Token::Case => Some(self.case_clause()),
            Token::Function => Some(self.function_def()),
            Token::Select => Some(self.select_clause()),
            Token::DblLBracket => Some(self.test_command()),
            Token::ArithCmd => Some(self.arith_command()),
            Token::Coproc => Some(self.coproc_command()),
            Token::Word | Token::Assignment | Token::Redirect => {
                Some(self.simple_command_or_function())
            }
            _ => None,
        };
        self.ctx.leave();
        node
    }

    fn collect_trailing_redirects(&mut self) -> Vec<Redirect> {
        let mut redirects = Vec::new();
        while self.peek_token(LexContext::Normal) == Token::Redirect {
            self.collect_redirect(&mut redirects, LexContext::Normal);
        }
        redirects
    }

    /// The expression of `((...))` or of a part of `for ((...))` (moved by `base` when given);
    /// its `$(...)` scripts are parsed from their own text (`resolveDrainedArithCmdExps`).
    /// Computed under a child context (a getter in the original): `Err` when it cannot finish.
    fn arithmetic(
        &self,
        text: &[u16],
        offset: usize,
        base: Option<usize>,
    ) -> Result<Option<ArithmeticExpression>, ()> {
        let child = self.ctx.child();
        let mut expression = parse_arithmetic_in(text, offset, &child);
        if let Some(expression) = expression.as_mut() {
            if let Some(base) = base {
                offset_arith(expression, base);
            }
            resolve_command_expansions(expression, &mut |_, inner| {
                let units: Vec<u16> = inner.encode_utf16().collect();
                parse_detached(&units, &child).map(Box::new)
            });
        }
        if child.failed() {
            Err(())
        } else {
            Ok(expression)
        }
    }

    /// arith_command := (( expr )). The original reads the token's fields after collecting the
    /// trailing redirects, from the token object the lexer has reused meanwhile: with a
    /// redirect, the node gets the position and (empty) value of the token after it.
    fn arith_command(&mut self) -> Node {
        self.tok.next(LexContext::CommandStart);
        let slot = self.tok.current_slot();
        self.redirects = self.collect_trailing_redirects();
        let tok = self.tok.slot(slot).clone();
        let expression = self.arithmetic(&tok.value, tok.pos + 2, None);
        Node::ArithmeticCommand(ArithmeticCommand {
            pos: tok.pos,
            end: tok.end,
            unresolved: expression.is_err(),
            expression: expression.unwrap_or(None),
            body: string(&tok.value),
        })
    }

    fn empty_command(pos: usize, end: usize, name: Option<Word>) -> Command {
        Command {
            pos,
            end,
            name,
            prefix: Vec::new(),
            suffix: Vec::new(),
            redirects: Vec::new(),
        }
    }

    /// coproc := COPROC [name] command [redirections]
    fn coproc_command(&mut self) -> Node {
        let start_tok = self.next_tok(LexContext::CommandStart);
        let pos = start_tok.pos;
        let t = self.peek_token(LexContext::CommandStart);
        if t != Token::Word && t != Token::Assignment && t != Token::Redirect {
            let body = self
                .pipeline()
                .unwrap_or_else(|| Node::Command(Parser::empty_command(pos, start_tok.end, None)));
            let mut all = std::mem::take(&mut self.redirects);
            all.extend(self.collect_trailing_redirects());
            let end = end_of(&all, body.end());
            return Node::Coproc(Coproc {
                pos,
                end,
                name: None,
                body: Box::new(body),
                redirects: all,
            });
        }
        let tentative_tok = self.next_tok(LexContext::CommandStart);
        let tentative = self.to_word(&tentative_tok);
        let Some(body) = self.pipeline() else {
            let command =
                Parser::empty_command(tentative.pos, tentative.end, Some(tentative.clone()));
            let redirects = self.collect_trailing_redirects();
            let end = end_of(&redirects, command.end);
            return Node::Coproc(Coproc {
                pos,
                end,
                name: None,
                body: Box::new(Node::Command(command)),
                redirects,
            });
        };
        if let Node::Command(mut command) = body {
            if let Some(name) = command.name.take() {
                command.suffix.insert(0, name);
            }
            command.pos = tentative.pos;
            command.name = Some(tentative);
            let redirects = self.collect_trailing_redirects();
            let end = end_of(&redirects, command.end);
            return Node::Coproc(Coproc {
                pos,
                end,
                name: None,
                body: Box::new(Node::Command(command)),
                redirects,
            });
        }
        let mut all = std::mem::take(&mut self.redirects);
        all.extend(self.collect_trailing_redirects());
        let end = end_of(&all, body.end());
        Node::Coproc(Coproc {
            pos,
            end,
            name: Some(tentative),
            body: Box::new(body),
            redirects: all,
        })
    }

    /// subshell := '(' list ')'
    fn subshell(&mut self) -> Subshell {
        let pos = self.tok.next(LexContext::CommandStart).pos;
        let commands = self.list();
        let close_end = self.accept_end(Token::RParen, LexContext::Normal);
        if close_end.is_none() {
            self.error_here("expected ')' to close subshell");
        }
        let end = close_end.unwrap_or(pos);
        self.redirects = self.collect_trailing_redirects();
        Subshell {
            pos,
            end,
            body: self.make_compound_list(commands),
        }
    }

    /// brace_group := '{' list '}'
    fn brace_group(&mut self) -> BraceGroup {
        let pos = self.tok.next(LexContext::CommandStart).pos;
        let commands = self.list();
        let close_end = self.accept_end(Token::RBrace, LexContext::Normal);
        if close_end.is_none() {
            self.error_here("expected '}' to close brace group");
        }
        let end = close_end.unwrap_or(pos);
        self.redirects = self.collect_trailing_redirects();
        BraceGroup {
            pos,
            end,
            body: self.make_compound_list(commands),
        }
    }

    /// if_clause := IF list THEN list (ELIF list THEN list)* [ELSE list] FI
    fn if_clause(&mut self) -> If {
        let pos = self.tok.next(LexContext::CommandStart).pos;
        let list = self.list();
        let clause = self.make_compound_list(list);
        self.skip_semi();
        if !self.accept(Token::Then, LexContext::CommandStart) {
            self.error_here("expected 'then'");
        }
        let list = self.list();
        let then = self.make_compound_list(list);
        self.skip_semi();
        let else_: Option<Box<Node>>;
        let end;
        if self.peek_token(LexContext::CommandStart) == Token::Elif {
            let elif = self.if_clause();
            end = elif.end;
            else_ = Some(Box::new(Node::If(elif)));
        } else if self.accept(Token::Else, LexContext::CommandStart) {
            let list = self.list();
            else_ = Some(Box::new(Node::CompoundList(self.make_compound_list(list))));
            self.skip_semi();
            let close_end = self.accept_end(Token::Fi, LexContext::CommandStart);
            if close_end.is_none() {
                self.error_here("expected 'fi' to close 'if'");
            }
            end = close_end.unwrap_or(pos);
        } else {
            else_ = None;
            let close_end = self.accept_end(Token::Fi, LexContext::CommandStart);
            if close_end.is_none() {
                self.error_here("expected 'fi' to close 'if'");
            }
            end = close_end.unwrap_or(pos);
        }
        self.redirects = self.collect_trailing_redirects();
        If {
            pos,
            end,
            clause,
            then,
            else_,
        }
    }

    /// `[IN word* (';'|NL)] DO list DONE` of `for` and `select`.
    fn loop_rest(&mut self, pos: usize, kind: &str) -> (Word, Vec<Word>, Vec<Statement>, usize) {
        let name = self.read_word(LexContext::Normal);
        let mut wordlist = Vec::new();
        self.skip_newlines(LexContext::CommandStart);
        if self.peek_token(LexContext::CommandStart) == Token::In {
            self.tok.next(LexContext::CommandStart);
            while self.peek_token(LexContext::Normal) == Token::Word {
                wordlist.push(self.read_word(LexContext::Normal));
            }
        }
        self.skip_semi();
        self.skip_newlines(LexContext::CommandStart);
        if !self.accept(Token::Do, LexContext::CommandStart) {
            self.error_here("expected 'do'");
        }
        let body = self.list();
        self.skip_semi();
        let close_end = self.accept_end(Token::Done, LexContext::CommandStart);
        if close_end.is_none() {
            self.error_here(&format!("expected 'done' to close '{kind}'"));
        }
        let end = close_end.unwrap_or(pos);
        self.redirects = self.collect_trailing_redirects();
        (name, wordlist, body, end)
    }

    /// for_clause := FOR word [IN word* (';'|NL)] DO list DONE | FOR '((' expr '))' ...
    fn for_clause(&mut self) -> Node {
        let pos = self.tok.next(LexContext::CommandStart).pos;
        if self.peek_token(LexContext::Normal) == Token::LParen {
            return self.c_style_for(pos);
        }
        let (name, wordlist, body, end) = self.loop_rest(pos, "for");
        Node::For(For {
            pos,
            end,
            name,
            wordlist,
            body: self.make_compound_list(body),
        })
    }

    fn arithmetic_for(
        &self,
        pos: usize,
        end: usize,
        body: CompoundList,
        exprs: &super::lexer::CStyleForExprs,
    ) -> Node {
        let part = |index: usize| {
            let text = &exprs.texts[index];
            if text.is_empty() {
                return Ok(None);
            }
            self.arithmetic(text, 0, Some(exprs.positions[index]))
        };
        let (initialize, test, update) = (part(0), part(1), part(2));
        Node::ArithmeticFor(ArithmeticFor {
            pos,
            end,
            body,
            unresolved: initialize.is_err() || test.is_err() || update.is_err(),
            initialize: initialize.unwrap_or(None),
            test: test.unwrap_or(None),
            update: update.unwrap_or(None),
        })
    }

    /// C-style for: (( expr; expr; expr )) [;|NL] do list done | { list }
    fn c_style_for(&mut self, pos: usize) -> Node {
        let exprs = self.tok.read_c_style_for_exprs();
        if self.peek_token(LexContext::CommandStart) == Token::Semi {
            self.tok.next(LexContext::CommandStart);
        }
        self.skip_newlines(LexContext::CommandStart);
        if self.peek_token(LexContext::CommandStart) == Token::LBrace {
            let group = self.brace_group();
            return self.arithmetic_for(pos, group.end, group.body, &exprs);
        }
        if !self.accept(Token::Do, LexContext::CommandStart) {
            self.error_here("expected 'do'");
        }
        let body = self.list();
        let close_end = self.accept_end(Token::Done, LexContext::CommandStart);
        if close_end.is_none() {
            self.error_here("expected 'done' to close 'for'");
        }
        let end = close_end.unwrap_or(pos);
        self.redirects = self.collect_trailing_redirects();
        let body = self.make_compound_list(body);
        self.arithmetic_for(pos, end, body, &exprs)
    }

    fn while_or_until(&mut self, kind: &str) -> Node {
        let pos = self.tok.next(LexContext::CommandStart).pos;
        let list = self.list();
        let clause = self.make_compound_list(list);
        self.skip_semi();
        if !self.accept(Token::Do, LexContext::CommandStart) {
            self.error_here("expected 'do'");
        }
        let body = self.list();
        self.skip_semi();
        let close_end = self.accept_end(Token::Done, LexContext::CommandStart);
        if close_end.is_none() {
            self.error_here(&format!("expected 'done' to close '{kind}'"));
        }
        let end = close_end.unwrap_or(pos);
        self.redirects = self.collect_trailing_redirects();
        Node::While(While {
            pos,
            end,
            kind: kind.to_string(),
            clause,
            body: self.make_compound_list(body),
        })
    }

    /// case_clause := CASE word IN (pattern) list (;; | ;& | ;;&) ... ESAC
    fn case_clause(&mut self) -> Node {
        let pos = self.tok.next(LexContext::CommandStart).pos;
        let word = self.read_word(LexContext::Normal);
        self.skip_newlines(LexContext::CommandStart);
        if !self.accept(Token::In, LexContext::CommandStart) {
            self.error_here("expected 'in' after 'case' word");
        }
        self.skip_newlines(LexContext::CommandStart);
        let mut items = Vec::new();
        let mut t = self.peek_token(LexContext::CommandStart);
        while t != Token::Esac && t != Token::Eof {
            let item_pos = self.tok.peek(LexContext::Normal).pos;
            self.accept(Token::LParen, LexContext::Normal);
            let mut pattern = Vec::new();
            t = self.peek_token(LexContext::Normal);
            while t != Token::RParen && t != Token::Eof {
                if t != Token::Pipe {
                    let tok = self.next_tok(LexContext::Normal);
                    pattern.push(self.to_word(&tok));
                } else {
                    self.tok.next(LexContext::Normal);
                }
                t = self.peek_token(LexContext::Normal);
            }
            let rparen_end = self.accept_end(Token::RParen, LexContext::Normal);
            let cmds = self.list();
            let mut item_end = rparen_end.unwrap_or(item_pos);
            if let Some(last) = cmds.last() {
                item_end = last.end;
            }
            let mut item = CaseItem {
                pos: item_pos,
                end: item_end,
                pattern,
                body: self.make_compound_list(cmds),
                terminator: None,
            };
            t = self.peek_token(LexContext::CommandStart);
            let terminator = match t {
                Token::DoubleSemi => Some(";;"),
                Token::SemiAmp => Some(";&"),
                Token::DoubleSemiAmp => Some(";;&"),
                _ => None,
            };
            if let Some(terminator) = terminator {
                let term_end = self.tok.next(LexContext::CommandStart).end;
                item.terminator = Some(terminator.to_string());
                item.end = term_end;
            }
            items.push(item);
            self.skip_newlines(LexContext::CommandStart);
            t = self.peek_token(LexContext::CommandStart);
        }
        let close_end = self.accept_end(Token::Esac, LexContext::CommandStart);
        if close_end.is_none() {
            self.error_here("expected 'esac' to close 'case'");
        }
        let end = close_end.unwrap_or(pos);
        self.redirects = self.collect_trailing_redirects();
        Node::Case(Case {
            pos,
            end,
            word,
            items,
        })
    }

    /// select_clause := SELECT word [IN word* (';'|NL)] DO list DONE
    fn select_clause(&mut self) -> Node {
        let pos = self.tok.next(LexContext::CommandStart).pos;
        let (name, wordlist, body, end) = self.loop_rest(pos, "select");
        Node::Select(Select {
            pos,
            end,
            name,
            wordlist,
            body: self.make_compound_list(body),
        })
    }

    /// test_command := [[ test_expr ]]
    fn test_command(&mut self) -> Node {
        let pos = self.tok.next(LexContext::CommandStart).pos;
        let expression = self.parse_test_or();
        let close_end = self.accept_end(Token::DblRBracket, LexContext::TestMode);
        if close_end.is_none() && self.peek_token(LexContext::Normal) == Token::Eof {
            self.error_here("expected ']]' to close '[['");
        }
        let end = close_end.unwrap_or(pos);
        self.redirects = self.collect_trailing_redirects();
        Node::TestCommand(TestCommand {
            pos,
            end,
            expression,
        })
    }

    /// test_or := test_and ('||' test_and)*
    fn parse_test_or(&mut self) -> TestExpression {
        let mut left = self.parse_test_and();
        while self.peek_token(LexContext::TestMode) == Token::Or {
            self.tok.next(LexContext::TestMode);
            let right = self.parse_test_and();
            left = TestExpression::Logical {
                pos: left.pos(),
                end: right.end(),
                operator: "||".to_string(),
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        left
    }

    /// test_and := test_not ('&&' test_not)*
    fn parse_test_and(&mut self) -> TestExpression {
        let mut left = self.parse_test_not();
        while self.peek_token(LexContext::TestMode) == Token::And {
            self.tok.next(LexContext::TestMode);
            let right = self.parse_test_not();
            left = TestExpression::Logical {
                pos: left.pos(),
                end: right.end(),
                operator: "&&".to_string(),
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        left
    }

    /// test_not := '!' test_not | test_primary
    fn parse_test_not(&mut self) -> TestExpression {
        if !self.ctx.enter() {
            let pos = self.tok.get_pos();
            return TestExpression::Unary {
                pos,
                end: pos,
                operator: "-n".to_string(),
                operand: Word::plain(String::new(), pos, pos),
            };
        }
        let peeked = self.tok.peek(LexContext::TestMode);
        let expression = if peeked.token == Token::Word && units_eq(&peeked.value, "!") {
            let not_pos = self.tok.next(LexContext::TestMode).pos;
            let operand = self.parse_test_not();
            TestExpression::Not {
                pos: not_pos,
                end: operand.end(),
                operand: Box::new(operand),
            }
        } else {
            self.parse_test_primary()
        };
        self.ctx.leave();
        expression
    }

    /// test_primary := '(' test_or ')' | unary_op word | word binary_op word | word
    fn parse_test_primary(&mut self) -> TestExpression {
        if self.peek_token(LexContext::TestMode) == Token::LParen {
            let open_pos = self.tok.next(LexContext::TestMode).pos;
            let expression = self.parse_test_or();
            let close_end = self.accept_end(Token::RParen, LexContext::TestMode);
            if close_end.is_none() {
                self.error_here("expected ')' to close test group");
            }
            let end = close_end.unwrap_or(open_pos);
            return TestExpression::Group {
                pos: open_pos,
                end,
                expression: Box::new(expression),
            };
        }
        let first = self.next_tok(LexContext::TestMode);
        let val = string(&first.value);
        if UNARY_TEST_OPS.contains(&val.as_str())
            && self.peek_token(LexContext::TestMode) == Token::Word
        {
            let operand = self.read_word(LexContext::TestMode);
            return TestExpression::Unary {
                pos: first.pos,
                end: operand.end,
                operator: val,
                operand,
            };
        }
        let peeked = self.tok.peek(LexContext::TestMode);
        if peeked.token == Token::Word && BINARY_TEST_OPS.contains(&string(&peeked.value).as_str())
        {
            let op = string(&self.tok.next(LexContext::TestMode).value);
            let right = if op == "=~" {
                let tok = self.tok.read_test_regex_word();
                self.to_word(&tok)
            } else {
                self.read_word(LexContext::TestMode)
            };
            let left = self.word_at(first.pos, first.end);
            return TestExpression::Binary {
                pos: first.pos,
                end: right.end,
                operator: op,
                left,
                right,
            };
        }
        let operand = self.word_at(first.pos, first.end);
        TestExpression::Unary {
            pos: first.pos,
            end: operand.end,
            operator: "-n".to_string(),
            operand,
        }
    }

    /// function_def with the `function` keyword.
    fn function_def(&mut self) -> Node {
        let pos = self.tok.next(LexContext::CommandStart).pos;
        let name = self.read_word(LexContext::Normal);
        if self.peek_token(LexContext::CommandStart) == Token::LParen {
            self.tok.next(LexContext::CommandStart);
            if !self.accept(Token::RParen, LexContext::CommandStart) {
                self.error_here("expected ')' after '('");
            }
        }
        self.skip_newlines(LexContext::CommandStart);
        let body = self.command_as_body();
        let redirects = std::mem::take(&mut self.redirects);
        let end = end_of(&redirects, body.end());
        Node::Function(Function {
            pos,
            end,
            name,
            body: Box::new(body),
            redirects,
        })
    }

    /// simple_command, or function_def (`word '(' ')' body`).
    fn simple_command_or_function(&mut self) -> Node {
        let mut prefix = Vec::new();
        let mut redirects: Vec<Redirect> = Vec::new();
        let cmd_pos = self.tok.peek(LexContext::CommandStart).pos;
        let mut last_end = cmd_pos;
        while self.peek_token(LexContext::CommandStart) == Token::Assignment {
            let t = self.next_tok(LexContext::CommandStart);
            last_end = t.end;
            prefix.push(self.parse_assignment(&t));
        }
        while self.peek_token(LexContext::CommandStart) == Token::Redirect {
            self.collect_redirect(&mut redirects, LexContext::CommandStart);
            last_end = end_of(&redirects, last_end);
        }
        if self.peek_token(LexContext::Normal) != Token::Word {
            if !prefix.is_empty() {
                return Node::Command(Command {
                    pos: cmd_pos,
                    end: last_end,
                    name: None,
                    prefix,
                    suffix: Vec::new(),
                    redirects,
                });
            }
            return Node::Command(Parser::empty_command(cmd_pos, last_end, None));
        }
        let name = self.read_word(LexContext::Normal);
        last_end = name.end;
        if self.peek_token(LexContext::Normal) == Token::LParen {
            self.tok.next(LexContext::Normal);
            if self.peek_token(LexContext::Normal) == Token::RParen {
                self.tok.next(LexContext::Normal);
                self.skip_newlines(LexContext::CommandStart);
                let body = self.command_as_body();
                let body_redirects = std::mem::take(&mut self.redirects);
                let end = end_of(&body_redirects, body.end());
                return Node::Function(Function {
                    pos: name.pos,
                    end,
                    name,
                    body: Box::new(body),
                    redirects: body_redirects,
                });
            }
        }
        let mut suffix = Vec::new();
        loop {
            let st = self.peek_token(LexContext::Normal);
            if st == Token::Word || st == Token::Assignment {
                let word = self.read_word(LexContext::Normal);
                last_end = word.end;
                suffix.push(word);
            } else if st == Token::Redirect {
                self.collect_redirect(&mut redirects, LexContext::Normal);
                last_end = end_of(&redirects, last_end);
            } else {
                break;
            }
        }
        Node::Command(Command {
            pos: cmd_pos,
            end: last_end,
            name: Some(name),
            prefix,
            suffix,
            redirects,
        })
    }

    fn collect_redirect(&mut self, redirects: &mut Vec<Redirect>, ctx: LexContext) {
        let t = self.next_tok(ctx);
        let value = string(&t.value);
        let operator = REDIRECT_OPS
            .iter()
            .find(|op| **op == value)
            .copied()
            .unwrap_or(">");
        let mut redirect = Redirect {
            pos: t.pos,
            end: t.end,
            operator: operator.to_string(),
            target: None,
            file_descriptor: t.file_descriptor,
            variable_name: t.variable_name.as_deref().map(string),
            content: t.content.as_deref().map(string),
            heredoc_quoted: None,
            body: None,
            heredoc_slot: None,
        };
        if let Some(content) = &t.content {
            let parts = compute_word_parts(self.source, t.target_pos, t.target_end, self.ctx);
            redirect.target = Some(resolved_word(
                string(content),
                t.target_pos,
                t.target_end,
                parts,
            ));
        }
        if value == "<<" || value == "<<-" {
            let slot = self.here_doc_slots;
            self.here_doc_slots += 1;
            redirect.heredoc_slot = Some(slot);
            self.tok.register_here_doc_target(slot);
        }
        redirects.push(redirect);
    }

    fn command_as_body(&mut self) -> Node {
        match self.peek_token(LexContext::CommandStart) {
            Token::LBrace => return Node::BraceGroup(self.brace_group()),
            Token::LParen => return Node::Subshell(self.subshell()),
            _ => {}
        }
        let command = self.command();
        let p = self.tok.get_pos();
        command.unwrap_or(Node::CompoundList(CompoundList {
            pos: p,
            end: p,
            commands: Vec::new(),
        }))
    }

    fn read_word(&mut self, ctx: LexContext) -> Word {
        let tok = self.next_tok(ctx);
        self.to_word(&tok)
    }

    fn to_word(&self, tok: &TokenValue) -> Word {
        self.word_at(tok.pos, tok.end)
    }

    /// `new WordImpl(source.slice(pos, end), pos, end, source)`.
    fn word_at(&self, pos: usize, end: usize) -> Word {
        let parts = compute_word_parts(self.source, pos, end, self.ctx);
        resolved_word(string(&slice16(self.source, pos, end)), pos, end, parts)
    }

    fn parse_assignment(&self, tok: &TokenValue) -> AssignmentPrefix {
        let text = slice16(self.source, tok.pos, tok.end);
        let mut result = AssignmentPrefix {
            pos: tok.pos,
            end: tok.end,
            text: string(&text),
            name: None,
            value: None,
            append: None,
            index: None,
            array: None,
        };
        let eq_idx = match index_of(&text, '=' as u16, 0) {
            Some(index) if index > 0 => index,
            _ => return result,
        };
        let mut name_end = eq_idx;
        let mut append = false;
        let mut index = None;
        if text[eq_idx - 1] == CH_PLUS {
            append = true;
            name_end = eq_idx - 1;
        }
        if let Some(bracket) = index_of(&text, CH_LBRACKET, 0)
            && bracket > 0
            && bracket < name_end
            && let Some(rbracket) = index_of(&text, CH_RBRACKET, bracket)
            && rbracket > bracket
            && rbracket + 1 == name_end
        {
            index = Some(string(&text[bracket + 1..rbracket]));
            name_end = bracket;
        }
        result.name = Some(string(&text[..name_end]));
        if append {
            result.append = Some(true);
        }
        if index.is_some() {
            result.index = index;
        }
        let val_start = eq_idx + 1;
        let val_text = slice16(&text, val_start, text.len());
        if val_text.first() == Some(&CH_LPAREN) && val_text.last() == Some(&CH_RPAREN) {
            let inner = slice16(&val_text, 1, val_text.len().saturating_sub(1));
            let array_offset = tok.pos + val_start + 1;
            result.array = Some(self.parse_array_elements(&inner, array_offset));
        } else {
            let pos = tok.pos + val_start;
            let parts = compute_word_parts(self.source, pos, tok.end, self.ctx);
            result.value = Some(resolved_word(string(&val_text), pos, tok.end, parts));
        }
        result
    }

    fn parse_array_elements(&self, inner: &[u16], offset: usize) -> Vec<Word> {
        let mut sub = Lexer::new(inner, 0, inner.len(), self.ctx);
        let mut elements = Vec::new();
        while sub.peek(LexContext::Normal).token != Token::Eof {
            if sub.peek(LexContext::Normal).token == Token::Newline {
                sub.next(LexContext::Normal);
                continue;
            }
            let t = sub.next(LexContext::Normal);
            if t.token == Token::Word || t.token == Token::Assignment {
                let (pos, end) = (t.pos + offset, t.end + offset);
                elements.push(self.word_at(pos, end));
            }
        }
        elements
    }

    fn make_compound_list(&self, commands: Vec<Statement>) -> CompoundList {
        let p = self.tok.get_pos();
        let pos = commands.first().map_or(p, |statement| statement.pos);
        let end = commands.last().map_or(p, |statement| statement.end);
        CompoundList { pos, end, commands }
    }
}

// ---- here-document bodies ----

fn patch_redirects(redirects: &mut [Redirect], fills: &[Option<HereDocFill>]) {
    for redirect in redirects {
        let Some(slot) = redirect.heredoc_slot else {
            continue;
        };
        if let Some(Some(fill)) = fills.get(slot) {
            redirect.content = Some(fill.content.clone());
            if fill.quoted {
                redirect.heredoc_quoted = Some(true);
            } else if let Some(body) = &fill.body {
                redirect.body = Some(body.clone());
            }
        }
    }
}

fn patch_list(list: &mut CompoundList, fills: &[Option<HereDocFill>]) {
    for statement in &mut list.commands {
        patch_statement(statement, fills);
    }
}

fn patch_statement(statement: &mut Statement, fills: &[Option<HereDocFill>]) {
    patch_node(&mut statement.command, fills);
    patch_redirects(&mut statement.redirects, fills);
}

fn patch_node(node: &mut Node, fills: &[Option<HereDocFill>]) {
    match node {
        Node::Command(n) => patch_redirects(&mut n.redirects, fills),
        Node::Pipeline(n) => n.commands.iter_mut().for_each(|c| patch_node(c, fills)),
        Node::AndOr(n) => n.commands.iter_mut().for_each(|c| patch_node(c, fills)),
        Node::If(n) => {
            patch_list(&mut n.clause, fills);
            patch_list(&mut n.then, fills);
            if let Some(else_) = n.else_.as_mut() {
                patch_node(else_, fills);
            }
        }
        Node::For(n) => patch_list(&mut n.body, fills),
        Node::ArithmeticFor(n) => patch_list(&mut n.body, fills),
        Node::Select(n) => patch_list(&mut n.body, fills),
        Node::While(n) => {
            patch_list(&mut n.clause, fills);
            patch_list(&mut n.body, fills);
        }
        Node::Function(n) => {
            patch_node(&mut n.body, fills);
            patch_redirects(&mut n.redirects, fills);
        }
        Node::Subshell(n) => patch_list(&mut n.body, fills),
        Node::BraceGroup(n) => patch_list(&mut n.body, fills),
        Node::CompoundList(n) => patch_list(n, fills),
        Node::Case(n) => n
            .items
            .iter_mut()
            .for_each(|item| patch_list(&mut item.body, fills)),
        Node::Coproc(n) => {
            patch_node(&mut n.body, fills);
            patch_redirects(&mut n.redirects, fills);
        }
        Node::TestCommand(_) | Node::ArithmeticCommand(_) => {}
        Node::Statement(n) => patch_statement(n, fills),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The inputs of the differential table, one per line; lanes/t2/unbash_probe.ts reads this
    /// block from this file. Escapes: `\\` one backslash, `\n` line feed, `\t` tab, `\r`
    /// carriage return, `\e{HEX}` a code point; any other backslash stays.
    const UNBASH_CASES: &str = r##"
ls
ls -la /some/dir
  ls   -la
echo hello world
echo a"b"'c'$d
echo "$x$y" "${x}a" '$x'
a\ b \$x "a\"b" "a\\\\b" "a\\nb" 'a\b'
echo "a $(b "c d") e"
echo $'a\\nb\\tc\\\\d\\'e\\"f\\ag\\bh\\ei\\Ej\\fk\\vl\\qm'
echo $'\\'' $"loc" $"a $x b" "$" "$"" x
echo $@ $* $# $? $- $$ $! $0 $1 $12 $ a$ $% $_x $x_1
echo ${x} ${#x} ${x:-d} ${x:=d} ${x:+a} ${x:?e} ${x-d} ${x=d} ${x+a} ${x?e}
echo ${x#p} ${x##p} ${x%s} ${x%%s} ${x/a/b} ${x//a/b} ${x/#a/b} ${x/%a/b} ${x/a}
echo ${x^} ${x^^} ${x,} ${x,,} ${x^^[a-z]} ${x,p} ${x@Q} ${x@} ${!x} ${!x[@]} ${!x*}
echo ${x[1]} ${#x[@]} ${x[@]:1:2} ${x:1} ${x:1:2} ${x: -1} ${x:(-1)} ${x:a:b:c}
echo ${##} ${#} ${#-} ${#x[1]} ${#@} ${1} ${10} ${@} ${*} ${?} ${$} ${!} ${-} ${~x} ${x~}
echo ${x:-$(ls)} ${x:-"a b"} ${x:-'a'} ${x/"a"/b} ${x:-${y:-z}} ${x/a\/b/c} ${x:-`pwd`}
echo ${x:-$(echo "${y:-z}")} "${x:-$(a)}" ${x//[0-9]/} ${x/{a,b}/c} ${x:-{}}
echo ${ echo hi; } ${| REPLY=1; } ${	cmd;} "${ x; }"
echo $(ls) $( ls -la ) $(echo $(pwd)) `ls` "$(ls)" "`ls`" $()
echo `echo \`pwd\`` `a\$b` `a\\\\b` `a\qb` "`a\`b\``"
echo $(case x in a) echo;; esac) $(echo ")") $(echo ')') $(a\)) $(echo `)`)
echo $(case x in (a) b;; esac; echo esac) $(lowercase) $(x case) $(case)
echo $((1+2)) $(( a * (b + c) )) $((x++)) $((++x)) $((x--)) $((--x))
echo $((a ? b : c)) $((a ? b ? c : d : e)) $((-x)) $((!x)) $((~x)) $((+x))
echo $((x<<2)) $((x>>=1)) $((a**b**c)) $((a=b=c)) $((2#101)) $((arr[1]+2))
echo $(($x+$(echo 1))) $((${x}+1)) $(( $((1+1)) * 2 )) $((a,b)) $((a&&b||c))
echo $((a|b^c&d)) $((a==b!=c)) $((a<=b>=c<d>e)) $((a%b/c*d)) $(( )) $((a<<=b|=c^=d&=e))
echo $((x+=1,y-=2,z*=3,w/=4,v%=5)) $((a!=b)) $((!a!=b)) $((a@b)) $((a ? : b)) $((x[a[1]]))
echo $((1+2) $(( (1+2) ) $((`echo 1` + 2)) $(( $(a) + $(b) ))
((x++))
(( a = 1 + 2 )) > out
((x)) && echo y
for ((i=0; i<10; i++)); do echo $i; done
for ((;;)) { break; }
for (( i = 0 ; i < $(wc -l) ; i++ )) do :; done
for ((i=0;i<"3";i++)); do :; done
for (( x )); do :; done
for ((a; b; c; d)) do :; done
ls ?(a|b) *(x) +(y) @(z) !(w) a=(1 2) x@(a)y !(a|b)c
ls '?'(a) "@"(b) \*(c)
echo {a,b} {1..3} a{b,c}d {a} { a,b} {a,b {a..} {..b} {a\,b,c} {a,{b,c}}
echo {a;b} x{,} {a,b}{c,d}
cat > f >> g < h 2> e 2>&1 &> a &>> b <> c <& 0 >& 2 >| d
cmd {fd}> f 3< f 10>&- {x}>&2 {}>f {a b}>f
cmd > "$f" > $(echo f) > 'q' > a\ b
cat < <(ls) > >(wc) 2> >(err)
diff <(a) >(b) <(c)d
echo >
echo >
echo 2>
echo 2>\nls
cat <<< "here" <<<$x <<< 'q'
cat <<EOF\nhello\nEOF
cat <<'EOF'\n$x\nEOF
cat <<"EOF"\n$x\nEOF
cat <<\EOF\n$x\nEOF
cat <<"E\"F"\n$x\nE"F
cat <<-EOF\n\t$x\n\tEOF
cat <<EOF | grep x\n$HOME\nEOF
cat <<A <<B\na $y\nA\nb $x\nB
cat <<EOF\nno end $x
cat <<EOF\n\\$x \\`y\\` \\\\ $(z) `w` ${v} $1 $\nEOF
x=$(cat <<EOF\n$y\nEOF\n)
cat <<EOF; echo $x\nbody $a\nEOF\necho after
cat <<EOF\n$\nEOF
cat <<EOF\n\\\nEOF
cat <<EOF\nplain text only\nEOF
cat <<EOF >out\n${x:-$(ls)}\nEOF
cat <<
cat << EOF\nx\n EOF\nEOF
a; b
a & b
a &
a && b || c
a | b |& c
! a
time a
time -p a
! a | b
time ! a | b
time
!
a &&\n b
a |\n b
a ;\n\n b\n
a;;b
a &; b
a; & b
(a; b)
{ a; b; }
( a ) > f
{ a; } 2>&1 | b
( a ) | ( b ) > c
{ a; } > f && b
a > f | b > g
if a; then b; fi
if a; then b; elif c; then d; else e; fi
if a; then b; elif c; then d; elif e; then f; fi > out
if a\nthen b\nfi
if a; then b; fi 2>/dev/null | c
for x in a b; do echo $x; done
for x; do :; done
for x do :; done
for x in; do :; done
for x in a b\ndo\n:\ndone
while true; do :; done
until false; do :; done
while read l; do echo $l; done < f
case $x in a) echo a;; b|c) echo bc;& *) echo d;;& esac
case x in (a) b;; esac
case x in\na)\nb\n;;\nesac
case x in a) ;; esac
case x in esac
case x in a|b|c) echo;; (*) ;; esac > f
select x in a b; do break; done
select x; do :; done
function f { echo; }
function f() ( echo )
function f\n{ :; }
f() { echo; }
f () { :; } > out
f() ( a ) 2>&1
f() ls
f() if a; then b; fi
f(
f( x
coproc cat
coproc NAME { cat; }
coproc { cat; } 2>/dev/null
coproc ls -la > f
coproc NAME ls
coproc a=1 b
coproc > f
coproc
coproc ( a ) | b
[[ -f x ]]
[[ a == b ]]
[[ $x =~ ^a(b|c)$ ]]
[[ $x =~ (a|b)$(c|d) ]] && y
[[ $x =~ a<b>c|d ]]
[[ ! -d x && ( a < b || c > d ) ]]
[[ x ]]
[[ -n $x ]] || [[ -z "$y" ]]
[[ a -eq 1 && b -ne 2 && c -lt 3 && d -le 4 && e -gt 5 && f -ge 6 ]]
[[ a -nt b || a -ot b || a -ef b || a != b || a = b ]]
[[ -a f || -b f || -c f || -e f || -g f || -h f || -k f || -p f || -r f || -s f ]]
[[ -t 1 || -u f || -v x || -w f || -x f || -N f || -S f || -L f || -G f || -O f || -R f ]]
[[\na\n==\nb\n]]
[[ ! ! a ]]
[[ ( ( a ) ) ]]
[[
[[ a
[[ a ==
[[ ( a ]]
[[ a ]] > f
[[ -f ]]
[[ == ]]
a=1
a=1 b=2 cmd
a+=1
a[1]=x
a[i+1]+=y
a=(1 2 3)
a=( "x y" $z\n'w' )
a=()
a=(#c\nx)
a=(#!x\ny)
a=(1 2) b
export a=1 b
declare -a b=(1 2)
local x=$(ls)
a=1 > f
"a"=b
a\=b
a=b=c
=a
1a=b
a[=b
a[1=b
a]=b
a=1 2>f cmd 3>g arg
a=$(echo "x")
a=`x` b="$(y)" c=${z}
ls # c
# only
ls #c\npwd
a#b
ls \#c
#!/bin/bash\nls
#!/bin/sh
#!/bin/sh\n
'unterminated
"unterminated
`unterminated
echo "a $(b
echo 'a\nb
(a
{ a
if a; then b
if a; b; fi
for x in a
while a
while a; do b
until a; do b; done
case x in a) b
case x
f(
$(
${
echo $(
echo ${x
echo $((
)
}
fi
done
then
else
esac
do
in
;
;;
&&
|
| a
a |
a &&
a ||
a |&
toString
valueOf
ls; toString; pwd
echo toString valueOf
x=1 if
ls; fi; pwd
ls; then pwd
ls }
ls; } ; pwd
ls ) pwd
echo \e{e9} caf\e{e9} "\e{65e5}\e{672c}" \e{1f600} '\e{1f600}' \e{1f600}=1
\e{3bb} -x \e{2028}a a\e{feff}b \e{a0}x
ls\r\n
ls \\\n-la
a\\\nb
"a\\\nb" 'c\\\nd'
echo $(echo $(echo $(echo $(echo hi))))
((((((1))))))
echo $(( ((((((1)))))) ))
x=$((y))$(z)`w`${v}$u"$t"'s'$'r'$"q"
echo "${x:-"a"}" "${x:-'b'}" "${x:-\"c\"}"
echo ${x:-a b} "${x[*]}" "${x[@]}" ${x[$i]} ${x[${i}]}
echo $x$(y)z $((1))x x$((1)) $x{a,b} {a,b}$x
echo "a\
b"
echo 'a
echo a"b
echo a`b
echo a$(b
echo a${b
echo a<(b
echo "<(x)" '>(y)' \<(z)
cd /some/dir && make -j8 all 2>&1 | tee log.txt
git log --oneline -5 | head -n 3; git status --short
find . -name '*.rs' -exec grep -l 'x' {} \; | xargs wc -l
for f in *.c; do tcc -run "$f" || exit 1; done
sed -i 's/a/b/g' f && echo done
awk '{print $1}' f | sort | uniq -c | sort -rn | head
tar -xzf a.tar.gz -C dir && ls dir
curl -s https://example.invalid/x?a=b | jq '.data[]'
echo "$(date +%Y-%m-%d)" >> log
[ -f x ] && cat x || echo none
test -d dir; echo $?
printf '%s\n' "$@"
eval "$(ssh-agent -s)"
exec 3>&1 4>&2
trap 'echo bye' EXIT
read -r -p "name: " name
let x=1+2
time (sleep 1; echo)
nohup cmd > out 2>&1 &
cmd1 | cmd2 &> f &
x=1; y=2; echo $((x+y))
if [ "$a" = "b" ]; then echo eq; else echo ne; fi
while IFS= read -r line; do echo "$line"; done < <(ls)
echo ${PATH//:/ }
echo $'\\x41\\101\\u0041'
"##;

    fn decode_line(line: &str) -> String {
        let units: Vec<char> = line.chars().collect();
        let mut out = String::new();
        let mut i = 0;
        while i < units.len() {
            let c = units[i];
            if c == '\\' && i + 1 < units.len() {
                match units[i + 1] {
                    '\\' => {
                        out.push('\\');
                        i += 2;
                        continue;
                    }
                    'n' => {
                        out.push('\n');
                        i += 2;
                        continue;
                    }
                    't' => {
                        out.push('\t');
                        i += 2;
                        continue;
                    }
                    'r' => {
                        out.push('\r');
                        i += 2;
                        continue;
                    }
                    's' => {
                        out.push(' ');
                        i += 2;
                        continue;
                    }
                    'e' if units.get(i + 2) == Some(&'{') => {
                        let close = (i + 3..units.len())
                            .find(|&j| units[j] == '}')
                            .expect("an escape of the case block is closed");
                        let hex: String = units[i + 3..close].iter().collect();
                        let code = u32::from_str_radix(&hex, 16).expect("a hex code point");
                        out.push(char::from_u32(code).expect("a valid code point"));
                        i = close + 1;
                        continue;
                    }
                    _ => {}
                }
            }
            out.push(c);
            i += 1;
        }
        out
    }

    /// The rows of lanes/t2/unbash_probe.ts, in its order.
    fn inputs() -> Vec<String> {
        let mut rows = Vec::new();
        for line in UNBASH_CASES.split('\n').filter(|line| !line.is_empty()) {
            let case = decode_line(line);
            rows.push(case.clone());
            rows.push(format!("echo $({case})"));
            rows.push(format!("f() {{\n{case}\n}} 2>&1"));
            rows.push(format!("cat <<E\n{case}\nE"));
        }
        rows
    }

    fn fnv(units: impl Iterator<Item = u16>) -> u32 {
        let mut hash: u32 = 0x811c_9dc5;
        for unit in units {
            hash ^= unit as u32;
            hash = hash.wrapping_mul(0x0100_0193);
        }
        hash
    }

    /// Fragments of the seeded random rows (same escapes as the case block; `\s` is a space).
    /// No bare `$` and no `$'`: the original loops forever on some unterminated `$'...\`.
    const UNBASH_FRAGMENTS: &str = r##"
ls
x
-la
\s
\s
\s
\t
\n
;
;;
;&
&
|
|&
&&
||
(
)
((
))
{
}
$(
${
$((
`
'
"
$"
\\
\\$
\\\n
<
>
<<
<<-
<<<
>>
2>
2>&1
&>
<>
>&
>|
<&
<(
>(
#
=
+=
a=
a[1]=
=(
[[
]]
[
]
if
then
elif
else
fi
for
in
do
done
while
until
case
esac
select
function
coproc
time
!
x)
EOF
E
-n
-f
==
=~
!=
-eq
$x
$1
$@
$#
${x}
${#x}
${x:-
${x/
${x#
:
:-
/
//
%
^
,
@
@(
*
*(
?
?(
+(
!(
{a,b}
{1..3}
~
0
1
2
toString
valueOf
++
--
**
<<=
.
*.rs
a\sb
"a\sb"
'q'
\e{e9}
\e{1f600}
"##;

    /// The seeded random rows of lanes/t2/unbash_probe.ts (`--random`), in its order.
    fn random_inputs(count: usize) -> Vec<String> {
        let fragments: Vec<String> = UNBASH_FRAGMENTS
            .split('\n')
            .filter(|line| !line.is_empty())
            .map(decode_line)
            .collect();
        let mut state: u32 = 0x9e37_79b9;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state
        };
        (0..count)
            .map(|_| {
                let n = 1 + next() % 16;
                (0..n)
                    .map(|_| fragments[(next() as usize) % fragments.len()].as_str())
                    .collect::<String>()
            })
            .collect()
    }

    /// Row count and combined digest, as the probe prints them, for `rows`; on a difference
    /// the rows' digests go to a file beside the test executable (named in the panic).
    fn assert_digests(rows: &[String], original: (usize, &str), name: &str) {
        let mut all = String::new();
        let mut lines = String::new();
        for (index, input) in rows.iter().enumerate() {
            // The original throws (stack overflow) where this parser fails, or when the probe
            // reads an unresolved part of the tree.
            let (digest, json) = match parse(input) {
                Ok(script) if script.has_unresolved() => ("throws!!".to_string(), String::new()),
                Ok(script) => {
                    let json = serde_json::to_string(&script.to_json()).expect("JSON text");
                    (format!("{:08x}", fnv(json.encode_utf16())), json)
                }
                Err(ParseFailure) => ("throws!!".to_string(), String::new()),
            };
            lines.push_str(&format!("{index}\t{digest}\t{input:?}\t{json}\n"));
            all.push_str(&digest);
        }
        let combined = format!("{:08x}", fnv(all.encode_utf16()));
        if (rows.len(), combined.as_str()) != original {
            let mut path = std::env::current_exe().expect("the test executable");
            path.set_file_name(format!("unbash-{name}-{}.txt", std::process::id()));
            std::fs::write(&path, &lines).expect("the row file is written");
            panic!(
                "rows {} combined {combined}, original {original:?}; rows in {}",
                rows.len(),
                path.display()
            );
        }
    }

    fn nested(open: &str, middle: &str, close: &str, n: usize, prefix: &str) -> String {
        format!("{prefix}{}{middle}{}", open.repeat(n), close.repeat(n))
    }

    /// Every recursive construct nested past `MAX_NESTING`: the parse fails, on a thread with
    /// half the default stack of a test thread, and the stack it used stays under 1 MiB.
    #[test]
    fn the_nesting_limit_fits_in_a_one_mebibyte_stack() {
        let handle = std::thread::Builder::new()
            .stack_size(1 << 20)
            .spawn(|| {
                let mut report = Vec::new();
                let cases = [
                    ("script", nested("$(", "x", ")", 400, "echo ")),
                    ("subshell", nested("(", "x", ")", 400, "")),
                    ("if", nested("if a; then ", "x", "; fi", 400, "")),
                    ("arith", nested("(", "1", ")", 400, "echo $((")),
                    ("unary", format!("echo $(({}1))", "-".repeat(400))),
                    ("assign", format!("echo $(({}1))", "a=".repeat(400))),
                    ("testnot", format!("[[ {}a ]]", "! ".repeat(400))),
                    ("dq", format!("echo {}", "$(\"".repeat(400))),
                    ("param", nested("${x:-", "y", "}", 400, "echo ")),
                ];
                for (name, input) in cases {
                    let ctx = ParseCtx::new();
                    let marker = 0u8;
                    let base = std::ptr::addr_of!(marker) as usize;
                    let units: Vec<u16> = input.encode_utf16().collect();
                    let script = parse_region_in(&units, 0, units.len(), &ctx);
                    let used = base - ctx.lowest_stack.get();
                    report.push(format!("{name} {used}"));
                    let limited = ctx.failed() || script.is_none_or(|s| s.has_unresolved());
                    assert!(limited, "{name} reaches the limit");
                    assert!(used < 1 << 20, "{name} used {used} bytes");
                }
                report.join(", ")
            })
            .expect("a thread for the test");
        let report = handle.join().expect("the parses fit in the stack");
        assert!(!report.is_empty(), "{report}");
    }

    /// `./x js lanes/t2/unbash_probe.ts`: 288 cases in four variants each.
    #[test]
    fn the_tree_equals_the_original_for_every_row_of_the_differential_table() {
        assert_digests(&inputs(), (1152, "5e5a1295"), "cases");
    }

    /// `./x js lanes/t2/unbash_probe.ts --random`.
    #[test]
    fn the_tree_equals_the_original_for_seeded_random_command_lines() {
        assert_digests(&random_inputs(4000), (4000, "a2217d67"), "random");
    }
}
