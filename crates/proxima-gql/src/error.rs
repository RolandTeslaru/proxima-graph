//! A query that can't be read: what's wrong, and where.

/// A lexing or parsing error at byte `at` of the query.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
#[error("{message} (at {at})")]
pub struct ParseError {
    pub at: usize,
    pub message: String,
}


impl ParseError {
    pub fn new(at: usize, message: impl Into<String>) -> Self {
        Self {
            at,
            message: message.into(),
        }
    }
}
