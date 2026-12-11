//! The syntax tree checked against the graph: every name resolved to a node type, link type, property or variable,
//! every expression given a type, every rule in `Code` enforced. Only `typecheck` builds a `CheckedQuery`, so the
//! planner can trust the one it's given.
//!
//! | File | Job |
//! |---|---|
//! | `typecheck` | the entry point and the walk: patterns, narrowing, conditions, then RETURN and ORDER BY |
//! | `scope` | the symbol table: each variable, and the names that find them |
//! | `narrow` | narrowing node types and link types until every hop agrees with its ends |
//! | `expr` | typing expressions: properties, comparisons, AND/OR/NOT, count |
//! | `checked` | what comes out |
//! | `error` | `TypeError`, and `Code`: one per rule |

mod checked;
mod error;
mod expr;
mod narrow;
mod scope;
mod typecheck;

pub use checked::*;
pub use error::{Code, TypeError};
pub use typecheck::{MAX_HOPS, typecheck};
