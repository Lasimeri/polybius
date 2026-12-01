//! `zc_libs::bash`: a parser for Bash command lines, a port of the `unbash` npm package (4.0.1)
//! that the command analysis of ZCodium calls (printer.js not ported: unused).

pub mod arithmetic;
pub mod chars;
pub mod lexer;
pub mod parser;
pub mod parts;
pub mod types;
pub mod word;
