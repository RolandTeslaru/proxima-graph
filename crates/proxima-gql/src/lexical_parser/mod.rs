//! Text to a syntax tree.
//!
//! 1. `lexer`: text to tokens (`token`).
//! 2. `parser`: tokens to a `Query` (`ast`), with every name and pattern keeping where it was written.
//!
//! Nothing here knows the graph.

pub mod ast;
mod error;
pub mod lexer;
mod parser;
pub mod token;

pub use error::ParseError;
pub use parser::parse;
