//! Port of `packages/model-option-map/src/parser.ts`: the recursive descent parser of the
//! restricted CEL language (conditional, `||`, `&&`, equality, relational, additive,
//! multiplicative, unary, primary; arrays and objects with string keys).
//!
//! Differences from the TypeScript:
//! - The operator fields are enums (`UnaryOperator`, `BinaryOperator`) instead of strings, so
//!   the evaluator's "unsupported operator" branch is reachable only for the two logical
//!   operators it answers before that branch.
//! - JavaScript turns runaway recursion into a catchable `RangeError`; Rust aborts the process.
//!   Model option maps arrive from settings and from the network, so the parser enforces two
//!   limits and reports them as ordinary `RestrictedCelError`s: at most `MAX_TOKENS` tokens and
//!   at most `MAX_NESTING_DEPTH` nested conditionals, parentheses, arrays, objects and unary
//!   operators. Together they bound the depth of the tree and so the recursion of the evaluator.
//! - `consume` and `expect` compare the token text only, not its kind, exactly as the
//!   TypeScript does (so the string literal `'}'` closes an object, `'.'` after an operand
//!   reads as member access, and so on); the tests pin this.

use std::collections::HashSet;

use crate::tokenizer::{RestrictedCelToken, RestrictedCelTokenKind, json_quote};
use crate::types::{JsonPrimitive, ModelOptionName, RestrictedCelError};

/// The most tokens `parse_restricted_cel` accepts (the end-of-source token included).
pub const MAX_TOKENS: usize = 1024;

/// The deepest nesting of conditionals, parentheses, arrays, objects and unary operators that
/// `parse_restricted_cel` accepts.
pub const MAX_NESTING_DEPTH: usize = 128;

/// A prefix operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOperator {
    /// `!`, logical not.
    Not,
    /// `-`, numeric negation.
    Negate,
    /// `+`, numeric identity.
    Plus,
}

impl UnaryOperator {
    /// The operator as written in the source.
    pub fn as_str(self) -> &'static str {
        match self {
            UnaryOperator::Not => "!",
            UnaryOperator::Negate => "-",
            UnaryOperator::Plus => "+",
        }
    }

    fn from_token(text: &str) -> Option<Self> {
        match text {
            "!" => Some(UnaryOperator::Not),
            "-" => Some(UnaryOperator::Negate),
            "+" => Some(UnaryOperator::Plus),
            _ => None,
        }
    }
}

/// An infix operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOperator {
    /// `||`
    Or,
    /// `&&`
    And,
    /// `==`
    Equal,
    /// `!=`
    NotEqual,
    /// `<`
    Less,
    /// `<=`
    LessEqual,
    /// `>`
    Greater,
    /// `>=`
    GreaterEqual,
    /// `+`
    Add,
    /// `-`
    Subtract,
    /// `*`
    Multiply,
    /// `/`
    Divide,
    /// `%`
    Remainder,
}

impl BinaryOperator {
    /// The operator as written in the source.
    pub fn as_str(self) -> &'static str {
        match self {
            BinaryOperator::Or => "||",
            BinaryOperator::And => "&&",
            BinaryOperator::Equal => "==",
            BinaryOperator::NotEqual => "!=",
            BinaryOperator::Less => "<",
            BinaryOperator::LessEqual => "<=",
            BinaryOperator::Greater => ">",
            BinaryOperator::GreaterEqual => ">=",
            BinaryOperator::Add => "+",
            BinaryOperator::Subtract => "-",
            BinaryOperator::Multiply => "*",
            BinaryOperator::Divide => "/",
            BinaryOperator::Remainder => "%",
        }
    }

    fn from_token(text: &str) -> Option<Self> {
        match text {
            "||" => Some(BinaryOperator::Or),
            "&&" => Some(BinaryOperator::And),
            "==" => Some(BinaryOperator::Equal),
            "!=" => Some(BinaryOperator::NotEqual),
            "<" => Some(BinaryOperator::Less),
            "<=" => Some(BinaryOperator::LessEqual),
            ">" => Some(BinaryOperator::Greater),
            ">=" => Some(BinaryOperator::GreaterEqual),
            "+" => Some(BinaryOperator::Add),
            "-" => Some(BinaryOperator::Subtract),
            "*" => Some(BinaryOperator::Multiply),
            "/" => Some(BinaryOperator::Divide),
            "%" => Some(BinaryOperator::Remainder),
            _ => None,
        }
    }
}

/// One `'key': value` entry of an object literal.
#[derive(Debug, Clone, PartialEq)]
pub struct RestrictedCelObjectEntry {
    /// The decoded key.
    pub key: String,
    /// The value expression.
    pub value: RestrictedCelExpression,
    /// The offset of the key token.
    pub offset: usize,
}

/// The syntax tree of a restricted CEL expression (`RestrictedCelExpression`). Every node
/// records the source offset that error messages report: the operator for a binary node, the
/// start of the condition for a conditional, the first token otherwise.
#[derive(Debug, Clone, PartialEq)]
pub enum RestrictedCelExpression {
    /// A string, number, boolean or `null` literal.
    Literal {
        /// The literal value.
        value: JsonPrimitive,
        /// Source offset.
        offset: usize,
    },
    /// The option variable (`reasoningLevel` or `maxOutputTokens`).
    Input {
        /// Source offset.
        offset: usize,
    },
    /// An array literal.
    Array {
        /// The element expressions.
        elements: Vec<RestrictedCelExpression>,
        /// Source offset.
        offset: usize,
    },
    /// An object literal with unique string keys.
    Object {
        /// The entries in source order.
        entries: Vec<RestrictedCelObjectEntry>,
        /// Source offset.
        offset: usize,
    },
    /// A prefix operator applied to an operand.
    Unary {
        /// The operator.
        operator: UnaryOperator,
        /// The operand.
        operand: Box<RestrictedCelExpression>,
        /// Source offset.
        offset: usize,
    },
    /// An infix operator applied to two operands.
    Binary {
        /// The operator.
        operator: BinaryOperator,
        /// The left operand.
        left: Box<RestrictedCelExpression>,
        /// The right operand.
        right: Box<RestrictedCelExpression>,
        /// Source offset (of the operator).
        offset: usize,
    },
    /// `condition ? when_true : when_false`.
    Conditional {
        /// The condition.
        condition: Box<RestrictedCelExpression>,
        /// The result when the condition is true.
        when_true: Box<RestrictedCelExpression>,
        /// The result when the condition is false.
        when_false: Box<RestrictedCelExpression>,
        /// Source offset (of the condition).
        offset: usize,
    },
}

impl RestrictedCelExpression {
    /// The source offset recorded in the node.
    pub fn offset(&self) -> usize {
        match self {
            RestrictedCelExpression::Literal { offset, .. }
            | RestrictedCelExpression::Input { offset }
            | RestrictedCelExpression::Array { offset, .. }
            | RestrictedCelExpression::Object { offset, .. }
            | RestrictedCelExpression::Unary { offset, .. }
            | RestrictedCelExpression::Binary { offset, .. }
            | RestrictedCelExpression::Conditional { offset, .. } => *offset,
        }
    }
}

/// True when `value` is finite and, if it is an integer, within the safe integer range: the
/// numbers that survive a trip through JSON unchanged.
pub(crate) fn is_json_safe_number(value: f64) -> bool {
    const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;
    value.is_finite() && !(value.fract() == 0.0 && value.abs() > MAX_SAFE_INTEGER)
}

/// Parses the tokens of one expression. `variable_name` is the one identifier the expression may
/// use for the option value.
pub fn parse_restricted_cel(
    tokens: &[RestrictedCelToken],
    variable_name: ModelOptionName,
) -> Result<RestrictedCelExpression, RestrictedCelError> {
    if tokens.len() > MAX_TOKENS {
        return Err(RestrictedCelError::new(
            "expression is too long",
            tokens[MAX_TOKENS].offset,
        ));
    }
    Parser {
        tokens,
        variable_name,
        index: 0,
        depth: 0,
    }
    .parse()
}

static EOF: RestrictedCelToken = RestrictedCelToken {
    kind: RestrictedCelTokenKind::Eof,
    value: String::new(),
    offset: 0,
    end: 0,
};

type ParseResult = Result<RestrictedCelExpression, RestrictedCelError>;

struct Parser<'a> {
    tokens: &'a [RestrictedCelToken],
    variable_name: ModelOptionName,
    index: usize,
    depth: usize,
}

impl Parser<'_> {
    fn parse(&mut self) -> ParseResult {
        let expression = self.parse_conditional()?;
        let trailing = self.current();
        if trailing.kind != RestrictedCelTokenKind::Eof {
            if trailing.value == "." {
                return Err(RestrictedCelError::new(
                    "member access is not supported",
                    trailing.offset,
                ));
            }
            if trailing.value == "(" {
                return Err(RestrictedCelError::new(
                    "function calls are not supported",
                    trailing.offset,
                ));
            }
            return Err(RestrictedCelError::new(
                format!("unexpected token {}", json_quote(&trailing.value)),
                trailing.offset,
            ));
        }
        Ok(expression)
    }

    /// Runs `body` one nesting level deeper, failing when the limit is exceeded.
    fn nested<T>(
        &mut self,
        body: impl FnOnce(&mut Self) -> Result<T, RestrictedCelError>,
    ) -> Result<T, RestrictedCelError> {
        if self.depth >= MAX_NESTING_DEPTH {
            return Err(RestrictedCelError::new(
                "expression is nested too deeply",
                self.current().offset,
            ));
        }
        self.depth += 1;
        let result = body(self);
        self.depth -= 1;
        result
    }

    fn parse_conditional(&mut self) -> ParseResult {
        self.nested(|parser| {
            let condition = parser.parse_logical_or()?;
            if !parser.consume("?") {
                return Ok(condition);
            }
            let when_true = parser.parse_conditional()?;
            parser.expect(":")?;
            let when_false = parser.parse_conditional()?;
            let offset = condition.offset();
            Ok(RestrictedCelExpression::Conditional {
                condition: Box::new(condition),
                when_true: Box::new(when_true),
                when_false: Box::new(when_false),
                offset,
            })
        })
    }

    fn parse_logical_or(&mut self) -> ParseResult {
        self.parse_binary(Self::parse_logical_and, &[BinaryOperator::Or])
    }

    fn parse_logical_and(&mut self) -> ParseResult {
        self.parse_binary(Self::parse_equality, &[BinaryOperator::And])
    }

    fn parse_equality(&mut self) -> ParseResult {
        self.parse_binary(
            Self::parse_relational,
            &[BinaryOperator::Equal, BinaryOperator::NotEqual],
        )
    }

    fn parse_relational(&mut self) -> ParseResult {
        self.parse_binary(
            Self::parse_additive,
            &[
                BinaryOperator::Less,
                BinaryOperator::LessEqual,
                BinaryOperator::Greater,
                BinaryOperator::GreaterEqual,
            ],
        )
    }

    fn parse_additive(&mut self) -> ParseResult {
        self.parse_binary(
            Self::parse_multiplicative,
            &[BinaryOperator::Add, BinaryOperator::Subtract],
        )
    }

    fn parse_multiplicative(&mut self) -> ParseResult {
        self.parse_binary(
            Self::parse_unary,
            &[
                BinaryOperator::Multiply,
                BinaryOperator::Divide,
                BinaryOperator::Remainder,
            ],
        )
    }

    fn parse_binary(
        &mut self,
        parse_operand: fn(&mut Self) -> ParseResult,
        operators: &[BinaryOperator],
    ) -> ParseResult {
        let mut expression = parse_operand(self)?;
        loop {
            let token = self.current();
            if token.kind != RestrictedCelTokenKind::Operator {
                break;
            }
            let Some(operator) = BinaryOperator::from_token(&token.value)
                .filter(|candidate| operators.contains(candidate))
            else {
                break;
            };
            let offset = token.offset;
            self.advance();
            let right = parse_operand(self)?;
            expression = RestrictedCelExpression::Binary {
                operator,
                left: Box::new(expression),
                right: Box::new(right),
                offset,
            };
        }
        Ok(expression)
    }

    fn parse_unary(&mut self) -> ParseResult {
        self.nested(|parser| {
            let token = parser.current();
            if token.kind == RestrictedCelTokenKind::Operator
                && let Some(operator) = UnaryOperator::from_token(&token.value)
            {
                let offset = token.offset;
                parser.advance();
                let operand = parser.parse_unary()?;
                return Ok(RestrictedCelExpression::Unary {
                    operator,
                    operand: Box::new(operand),
                    offset,
                });
            }
            parser.parse_primary()
        })
    }

    fn parse_primary(&mut self) -> ParseResult {
        let token = self.advance().clone();
        match token.kind {
            RestrictedCelTokenKind::Number => {
                let value = token
                    .value
                    .parse::<f64>()
                    .map_err(|_| RestrictedCelError::new("invalid number literal", token.offset))?;
                if !is_json_safe_number(value) {
                    return Err(RestrictedCelError::new(
                        "number literal is not JSON-safe",
                        token.offset,
                    ));
                }
                return Ok(RestrictedCelExpression::Literal {
                    value: JsonPrimitive::Number(value),
                    offset: token.offset,
                });
            }
            RestrictedCelTokenKind::String => {
                return Ok(RestrictedCelExpression::Literal {
                    value: JsonPrimitive::String(token.value),
                    offset: token.offset,
                });
            }
            RestrictedCelTokenKind::Identifier => {
                if self.current().value == "(" {
                    return Err(RestrictedCelError::new(
                        "function calls are not supported",
                        self.current().offset,
                    ));
                }
                if token.value == self.variable_name.as_str() {
                    return Ok(RestrictedCelExpression::Input {
                        offset: token.offset,
                    });
                }
                if token.value == "true" || token.value == "false" {
                    return Ok(RestrictedCelExpression::Literal {
                        value: JsonPrimitive::Bool(token.value == "true"),
                        offset: token.offset,
                    });
                }
                if token.value == "null" {
                    return Ok(RestrictedCelExpression::Literal {
                        value: JsonPrimitive::Null,
                        offset: token.offset,
                    });
                }
                return Err(RestrictedCelError::new(
                    format!("unknown identifier {}", json_quote(&token.value)),
                    token.offset,
                ));
            }
            RestrictedCelTokenKind::Operator
            | RestrictedCelTokenKind::Punctuation
            | RestrictedCelTokenKind::Eof => {}
        }
        if token.value == "(" {
            let expression = self.parse_conditional()?;
            self.expect(")")?;
            return Ok(expression);
        }
        if token.value == "[" {
            return self.parse_array(token.offset);
        }
        if token.value == "{" {
            return self.parse_object(token.offset);
        }
        Err(RestrictedCelError::new(
            format!("unexpected token {}", json_quote(&token.value)),
            token.offset,
        ))
    }

    fn parse_array(&mut self, offset: usize) -> ParseResult {
        let mut elements = Vec::new();
        if !self.consume("]") {
            loop {
                elements.push(self.parse_conditional()?);
                if !self.consume(",") {
                    break;
                }
            }
            self.expect("]")?;
        }
        Ok(RestrictedCelExpression::Array { elements, offset })
    }

    fn parse_object(&mut self, offset: usize) -> ParseResult {
        let mut entries: Vec<RestrictedCelObjectEntry> = Vec::new();
        let mut keys: HashSet<String> = HashSet::new();
        if !self.consume("}") {
            loop {
                let key = self.advance().clone();
                if key.kind != RestrictedCelTokenKind::String {
                    return Err(RestrictedCelError::new(
                        "object keys must be string literals",
                        key.offset,
                    ));
                }
                if keys.contains(&key.value) {
                    return Err(RestrictedCelError::new(
                        format!("duplicate object key {}", json_quote(&key.value)),
                        key.offset,
                    ));
                }
                keys.insert(key.value.clone());
                self.expect(":")?;
                let value = self.parse_conditional()?;
                entries.push(RestrictedCelObjectEntry {
                    key: key.value,
                    value,
                    offset: key.offset,
                });
                if !self.consume(",") {
                    break;
                }
            }
            self.expect("}")?;
        }
        Ok(RestrictedCelExpression::Object { entries, offset })
    }

    /// Advances past the current token when its text is `value` (whatever its kind).
    fn consume(&mut self, value: &str) -> bool {
        if self.current().value != value {
            return false;
        }
        self.index += 1;
        true
    }

    /// Like `consume`, but a different token is an error.
    fn expect(&mut self, value: &str) -> Result<(), RestrictedCelError> {
        let token = self.current();
        if token.value != value {
            return Err(RestrictedCelError::new(
                format!("expected {}", json_quote(value)),
                token.offset,
            ));
        }
        self.index += 1;
        Ok(())
    }

    /// The current token, moving past it unless it is the end of the source.
    fn advance(&mut self) -> &RestrictedCelToken {
        let index = self.index;
        if self.current().kind != RestrictedCelTokenKind::Eof {
            self.index += 1;
        }
        self.tokens
            .get(index)
            .or_else(|| self.tokens.last())
            .unwrap_or(&EOF)
    }

    /// The current token; the last one (the end of the source) when the index ran past the end.
    fn current(&self) -> &RestrictedCelToken {
        self.tokens
            .get(self.index)
            .or_else(|| self.tokens.last())
            .unwrap_or(&EOF)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokenizer::tokenize_restricted_cel;
    use RestrictedCelExpression as E;

    fn parse(source: &str) -> ParseResult {
        let tokens = tokenize_restricted_cel(source)?;
        parse_restricted_cel(&tokens, ModelOptionName::ReasoningLevel)
    }

    fn ok(source: &str) -> RestrictedCelExpression {
        parse(source).unwrap_or_else(|e| panic!("parse {source:?} failed: {e}"))
    }

    fn err(source: &str) -> String {
        match parse(source) {
            Ok(expression) => panic!("parse {source:?} succeeded: {expression:?}"),
            Err(error) => error.message,
        }
    }

    fn number(value: f64, offset: usize) -> RestrictedCelExpression {
        E::Literal {
            value: JsonPrimitive::Number(value),
            offset,
        }
    }

    fn binary(
        operator: BinaryOperator,
        left: RestrictedCelExpression,
        right: RestrictedCelExpression,
        offset: usize,
    ) -> RestrictedCelExpression {
        E::Binary {
            operator,
            left: Box::new(left),
            right: Box::new(right),
            offset,
        }
    }

    #[test]
    fn multiplication_binds_tighter_than_addition_and_binary_nodes_sit_at_their_operator() {
        assert_eq!(
            ok("2 + 3 * 4"),
            binary(
                BinaryOperator::Add,
                number(2.0, 0),
                binary(BinaryOperator::Multiply, number(3.0, 4), number(4.0, 8), 6),
                2
            )
        );
    }

    #[test]
    fn binary_operators_are_left_associative() {
        assert_eq!(
            ok("10 - 4 - 3"),
            binary(
                BinaryOperator::Subtract,
                binary(BinaryOperator::Subtract, number(10.0, 0), number(4.0, 5), 3),
                number(3.0, 9),
                7
            )
        );
    }

    #[test]
    fn conditional_is_right_associative_and_sits_at_its_condition() {
        let tree = ok("true ? 1 : false ? 2 : 3");
        let E::Conditional {
            condition,
            when_true,
            when_false,
            offset,
        } = tree
        else {
            panic!("conditional expected");
        };
        assert_eq!(offset, 0);
        assert_eq!(
            *condition,
            E::Literal {
                value: JsonPrimitive::Bool(true),
                offset: 0
            }
        );
        assert_eq!(*when_true, number(1.0, 7));
        assert!(matches!(*when_false, E::Conditional { offset: 11, .. }));
    }

    fn sexp(expression: &RestrictedCelExpression) -> String {
        match expression {
            E::Literal {
                value: JsonPrimitive::Number(number),
                ..
            } => number.to_string(),
            E::Literal {
                value: JsonPrimitive::String(text),
                ..
            } => json_quote(text),
            E::Literal {
                value: JsonPrimitive::Bool(flag),
                ..
            } => flag.to_string(),
            E::Literal {
                value: JsonPrimitive::Null,
                ..
            } => "null".to_string(),
            E::Input { .. } => "$".to_string(),
            E::Array { elements, .. } => {
                format!(
                    "[{}]",
                    elements.iter().map(sexp).collect::<Vec<_>>().join(" ")
                )
            }
            E::Object { entries, .. } => format!(
                "{{{}}}",
                entries
                    .iter()
                    .map(|e| format!("{}: {}", json_quote(&e.key), sexp(&e.value)))
                    .collect::<Vec<_>>()
                    .join(" ")
            ),
            E::Unary {
                operator, operand, ..
            } => format!("({} {})", operator.as_str(), sexp(operand)),
            E::Binary {
                operator,
                left,
                right,
                ..
            } => {
                format!("({} {} {})", operator.as_str(), sexp(left), sexp(right))
            }
            E::Conditional {
                condition,
                when_true,
                when_false,
                ..
            } => {
                format!(
                    "(? {} {} {})",
                    sexp(condition),
                    sexp(when_true),
                    sexp(when_false)
                )
            }
        }
    }

    #[test]
    fn precedence_chain_matches_cel() {
        // || < && < equality < relational < additive < multiplicative < unary
        assert_eq!(
            sexp(&ok("1 || 2 && 3 == 4 < 5 + 6 * 7")),
            "(|| 1 (&& 2 (== 3 (< 4 (+ 5 (* 6 7))))))"
        );
        assert_eq!(sexp(&ok("-1 * -2 + !3")), "(+ (* (- 1) (- 2)) (! 3))");
        assert_eq!(
            sexp(&ok("1 < 2 == 3 >= 4 != 5")),
            "(!= (== (< 1 2) (>= 3 4)) 5)"
        );
        assert_eq!(sexp(&ok("1 ? 2 : 3 ? 4 : 5")), "(? 1 2 (? 3 4 5))");
        assert_eq!(sexp(&ok("(1 ? 2 : 3) ? 4 : 5")), "(? (? 1 2 3) 4 5)");
        assert_eq!(
            sexp(&ok("[1, 'a' + \"b\", {'k': reasoningLevel}]")),
            "[1 (+ \"a\" \"b\") {\"k\": $}]"
        );
    }

    #[test]
    fn unary_operators_nest_and_record_their_offset() {
        assert_eq!(
            ok("!-+1"),
            E::Unary {
                operator: UnaryOperator::Not,
                operand: Box::new(E::Unary {
                    operator: UnaryOperator::Negate,
                    operand: Box::new(E::Unary {
                        operator: UnaryOperator::Plus,
                        operand: Box::new(number(1.0, 3)),
                        offset: 2
                    }),
                    offset: 1
                }),
                offset: 0
            }
        );
    }

    #[test]
    fn arrays_objects_and_the_variable_parse() {
        let tree = ok("{'a': [reasoningLevel, null], 'b': {}}");
        let E::Object { entries, offset } = tree else {
            panic!("object expected")
        };
        assert_eq!(offset, 0);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].key, "a");
        assert_eq!(entries[0].offset, 1);
        assert_eq!(
            entries[0].value,
            E::Array {
                elements: vec![
                    E::Input { offset: 7 },
                    E::Literal {
                        value: JsonPrimitive::Null,
                        offset: 23
                    }
                ],
                offset: 6
            }
        );
        assert_eq!(
            entries[1].value,
            E::Object {
                entries: vec![],
                offset: 35
            }
        );
    }

    #[test]
    fn variable_name_decides_what_is_the_input() {
        let tokens = tokenize_restricted_cel("maxOutputTokens").unwrap_or_default();
        assert_eq!(
            parse_restricted_cel(&tokens, ModelOptionName::MaxOutputTokens),
            Ok(E::Input { offset: 0 })
        );
        assert_eq!(
            parse_restricted_cel(&tokens, ModelOptionName::ReasoningLevel).map_err(|e| e.message),
            Err("unknown identifier \"maxOutputTokens\" at offset 0".to_string())
        );
    }

    #[test]
    fn syntax_errors_match_the_reference_messages_and_offsets() {
        let cases = [
            ("007", "unexpected token \"0\" at offset 1"),
            (".5", "unexpected token \".\" at offset 0"),
            ("1.", "member access is not supported at offset 1"),
            (
                "9007199254740992",
                "number literal is not JSON-safe at offset 0",
            ),
            ("1e309", "number literal is not JSON-safe at offset 0"),
            (
                "12345678901234567890",
                "number literal is not JSON-safe at offset 0",
            ),
            ("TRUE", "unknown identifier \"TRUE\" at offset 0"),
            ("1 <> 2", "unexpected token \">\" at offset 3"),
            ("true ? 1", "expected \":\" at offset 8"),
            ("true ? 1 :", "unexpected token \"\" at offset 10"),
            ("true ? : 2", "unexpected token \":\" at offset 7"),
            ("true : 2", "unexpected token \":\" at offset 5"),
            ("[1,]", "unexpected token \"]\" at offset 3"),
            ("[,]", "unexpected token \",\" at offset 1"),
            ("[1 2]", "expected \"]\" at offset 3"),
            ("[1, 2", "expected \"]\" at offset 5"),
            (
                "{'a': 1,}",
                "object keys must be string literals at offset 8",
            ),
            ("{,}", "object keys must be string literals at offset 1"),
            ("{'a'}", "expected \":\" at offset 4"),
            ("{'a': }", "unexpected token \"}\" at offset 6"),
            ("{a: 1}", "object keys must be string literals at offset 1"),
            ("{1: 2}", "object keys must be string literals at offset 1"),
            ("{'a': 1, 'b'", "expected \":\" at offset 12"),
            ("{'a': 1", "expected \"}\" at offset 7"),
            ("{'a': 1, 'a': 2}", "duplicate object key \"a\" at offset 9"),
            (
                "{'a': 1, \"a\": 2}",
                "duplicate object key \"a\" at offset 9",
            ),
            ("{'}'}", "unexpected token \"}\" at offset 4"),
            ("{'}': 1}", "unexpected token \":\" at offset 4"),
            ("{':' 1}", "expected \":\" at offset 5"),
            ("unknown", "unknown identifier \"unknown\" at offset 0"),
            (
                "reasoningLevel.field",
                "member access is not supported at offset 14",
            ),
            ("'a'.size", "member access is not supported at offset 3"),
            ("1.size", "member access is not supported at offset 1"),
            ("fn(value)", "function calls are not supported at offset 2"),
            ("true(1)", "function calls are not supported at offset 4"),
            ("(1)(2)", "function calls are not supported at offset 3"),
            ("1(2)", "function calls are not supported at offset 1"),
            (
                "reasoningLevel '.'",
                "member access is not supported at offset 15",
            ),
            (
                "reasoningLevel '('",
                "function calls are not supported at offset 15",
            ),
            ("reasoningLevel 'x'", "unexpected token \"x\" at offset 15"),
            (
                "reasoningLevel trailing",
                "unexpected token \"trailing\" at offset 15",
            ),
            ("1 )", "unexpected token \")\" at offset 2"),
            ("(", "unexpected token \"\" at offset 1"),
            ("()", "unexpected token \")\" at offset 1"),
            ("(1", "expected \")\" at offset 2"),
            ("(1))", "unexpected token \")\" at offset 3"),
            ("1 +", "unexpected token \"\" at offset 3"),
            ("* 2", "unexpected token \"*\" at offset 0"),
            ("1 * * 2", "unexpected token \"*\" at offset 4"),
            ("1 ! 2", "unexpected token \"!\" at offset 2"),
            ("{", "object keys must be string literals at offset 1"),
            ("[x for x in value]", "unknown identifier \"x\" at offset 1"),
            ("1 in [1]", "unexpected token \"in\" at offset 2"),
        ];
        for (source, message) in cases {
            assert_eq!(err(source), message, "source {source:?}");
        }
    }

    #[test]
    fn empty_token_slice_reads_as_the_end_of_the_source() {
        assert_eq!(
            parse_restricted_cel(&[], ModelOptionName::ReasoningLevel).map_err(|e| e.message),
            Err("unexpected token \"\" at offset 0".to_string())
        );
    }

    #[test]
    fn nesting_depth_is_limited_instead_of_overflowing_the_stack() {
        let deep = format!(
            "{}1{}",
            "(".repeat(MAX_NESTING_DEPTH + 8),
            ")".repeat(MAX_NESTING_DEPTH + 8)
        );
        assert!(err(&deep).starts_with("expression is nested too deeply at offset"));
        let unary = format!("{}1", "-".repeat(MAX_NESTING_DEPTH + 8));
        assert!(err(&unary).starts_with("expression is nested too deeply at offset"));
        let fine = format!(
            "{}1{}",
            "(".repeat(MAX_NESTING_DEPTH / 2 - 2),
            ")".repeat(MAX_NESTING_DEPTH / 2 - 2)
        );
        assert_eq!(ok(&fine), number(1.0, MAX_NESTING_DEPTH / 2 - 2));
    }

    #[test]
    fn token_count_is_limited() {
        let long = vec!["1"; MAX_TOKENS].join("+");
        assert!(err(&long).starts_with("expression is too long at offset"));
        let allowed = vec!["1"; (MAX_TOKENS - 1) / 2].join("+");
        assert!(parse(&allowed).is_ok());
    }

    #[test]
    fn json_safe_numbers() {
        assert!(is_json_safe_number(9_007_199_254_740_991.0));
        assert!(!is_json_safe_number(9_007_199_254_740_992.0));
        assert!(is_json_safe_number(0.1));
        assert!(is_json_safe_number(-0.0));
        assert!(!is_json_safe_number(f64::NAN));
        assert!(!is_json_safe_number(f64::INFINITY));
        assert!(!is_json_safe_number(1e300));
    }
}
