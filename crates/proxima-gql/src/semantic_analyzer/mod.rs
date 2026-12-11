//! The syntax tree checked against the graph: every name resolved to a node type, link type, property or variable,
//! every expression given a type, every rule in `Code` enforced. Only `typecheck` builds a `CheckedQuery`, so the
//! planner can trust the one it's given.
//!
//! | File | Job |
//! |---|---|
//! | `typecheck` | the entry point and the walk: patterns, narrowing, conditions, then RETURN and ORDER BY |
//! | `scope` | the symbol table: each variable, and the names that find them |
//! | `narrow` | narrowing node types and link types until every hop agrees with its ends |
//! | `expr` | typing expressions: properties, comparisons, AND/OR/NOT, count; and the type each parameter must have |
//! | `lint` | warnings about the whole query: patterns nothing links, LIMIT without ORDER BY |
//! | `params` | each request's parameter values, checked against those types |
//! | `checked` | what comes out |
//! | `error` | `TypeError`, and `Code`: one per rule |
//! | `warning` | `Warning`: valid, but probably not meant |

mod checked;
mod error;
mod expr;
mod lint;
mod narrow;
mod params;
mod scope;
mod typecheck;
mod warning;

pub use checked::*;
pub use error::{Code, TypeError};
pub use params::{ParamValue, check_parameters};
pub use typecheck::{MAX_HOPS, typecheck};
pub use warning::{Warning, WarningCode};
