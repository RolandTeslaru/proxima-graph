//! Queries that are valid but probably not what was meant. They run anyway; the warnings come back with the answer.

use std::ops::Range;


#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WarningCode {
    /// Patterns that share no variable and no condition: `MATCH (a:User), (d:Device)` pairs every User with every
    /// Device.
    UnlinkedPatterns,
    /// `x = NULL` or `x <> NULL`: a comparison with NULL is never true. `IS NULL` is what tests for it.
    ComparedWithNull,
    /// `LIMIT` or `OFFSET` without `ORDER BY`: which rows come back is up to the engine.
    LimitWithoutOrder,
    /// A parameter value the request gives but the query never uses.
    UnusedParameter,
}


#[derive(Clone, Debug, PartialEq)]
pub struct Warning {
    pub code: WarningCode,
    pub message: String,
    pub at: Option<Range<usize>>,
}


impl Warning {
    pub(crate) fn new(
        code: WarningCode,
        message: impl Into<String>,
        at: Option<Range<usize>>,
    ) -> Self {
        Self {
            code,
            message: message.into(),
            at,
        }
    }
}
