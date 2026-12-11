//! GQL (ISO/IEC 39075), the part ProximaDB answers: text to a syntax tree.
//!
//! 1. `lexer`: text to tokens (`token`).
//! 2. `parser`: tokens to a `Query` (`ast`), with every name and pattern keeping where it was written.
//!
//! Nothing here knows the graph. Checking a query against a schema (unknown labels, a link type between the wrong
//! node types, an unbounded repeat) and planning it come after.

pub mod ast;
mod error;
pub mod lexer;
mod parser;
pub mod token;

pub use error::ParseError;
pub use parser::parse;
