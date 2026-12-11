//! GQL (ISO/IEC 39075), the part ProximaDB answers: from query text to a query checked against the graph.
//!
//! | Module | Takes | Gives |
//! |---|---|---|
//! | `lexical_parser` | query text | a syntax tree (`lexical_parser::ast::Query`) |
//! | `semantic_analyzer` | the syntax tree and the graph | the tree with its names resolved and checked |
//!
//! Planning and running the checked query is `proxima-planner`'s.

pub mod lexical_parser;
pub mod semantic_analyzer;
