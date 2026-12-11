//! What the lexer produces and the parser reads: tokens, each with where it starts and ends in the query.

#[derive(Clone, Debug, PartialEq)]
pub enum Token {
    Word(String),
    /// A backquoted name: always a name, never a keyword.
    Quoted(String),
    Integer(i64),
    Float(f64),
    Text(String),
    /// `$name`
    Parameter(String),

    LeftParen,
    RightParen,
    LeftBracket,
    RightBracket,
    LeftBrace,
    RightBrace,
    Comma,
    Colon,
    Dot,
    Bar,
    Ampersand,
    Exclamation,
    Percent,
    Star,
    Plus,
    Equals,
    NotEquals,
    Less,
    LessEquals,
    Greater,
    GreaterEquals,
    /// `-`
    Dash,
    /// `->`
    RightArrow,
    /// `<-`
    LeftArrow,
}


/// A token and the byte range it came from.
#[derive(Clone, Debug, PartialEq)]
pub struct Spanned {
    pub token: Token,
    pub start: usize,
    pub end: usize,
}
