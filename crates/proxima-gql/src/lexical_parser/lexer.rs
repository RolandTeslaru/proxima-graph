//! Text to tokens (`token.rs`). Each token keeps where it starts and ends in the query, for error messages.
//!
//! Words (`MATCH`, `User`, `ana`) are all `Word`; the parser decides which are keywords, case-insensitively, so a
//! property may be called `limit`. A backquoted word (`` `two words` ``) is a word that is never a keyword.

use super::error::ParseError;
use super::token::{Spanned, Token};


/// The query's tokens, in order.
pub fn tokens(text: &str) -> Result<Vec<Spanned>, ParseError> {
    let mut lexer = Lexer {
        text,
        bytes: text.as_bytes(),
        at: 0,
    };
    let mut out = Vec::new();

    while let Some(token) = lexer.next()? {
        out.push(token);
    }

    Ok(out)
}


struct Lexer<'t> {
    text: &'t str,
    bytes: &'t [u8],
    at: usize,
}


impl Lexer<'_> {
    fn peek(&self, ahead: usize) -> Option<u8> {
        self.bytes.get(self.at + ahead).copied()
    }


    fn next(&mut self) -> Result<Option<Spanned>, ParseError> {
        self.skip_space_and_comments()?;

        let start = self.at;

        let Some(byte) = self.peek(0) else {
            return Ok(None);
        };

        let token = match byte {
            b'(' => self.single(Token::LeftParen),
            b')' => self.single(Token::RightParen),
            b'[' => self.single(Token::LeftBracket),
            b']' => self.single(Token::RightBracket),
            b'{' => self.single(Token::LeftBrace),
            b'}' => self.single(Token::RightBrace),
            b',' => self.single(Token::Comma),
            b':' => self.single(Token::Colon),
            b'|' => self.single(Token::Bar),
            b'&' => self.single(Token::Ampersand),
            b'!' => self.single(Token::Exclamation),
            b'%' => self.single(Token::Percent),
            b'*' => self.single(Token::Star),
            b'+' => self.single(Token::Plus),
            b'=' => self.single(Token::Equals),

            b'.' if self.peek(1).is_some_and(|b| b.is_ascii_digit()) => self.number()?,
            b'.' => self.single(Token::Dot),

            b'-' if self.peek(1) == Some(b'>') => self.double(Token::RightArrow),
            b'-' => self.single(Token::Dash),

            b'<' => match self.peek(1) {
                Some(b'-') => self.double(Token::LeftArrow),
                Some(b'=') => self.double(Token::LessEquals),
                Some(b'>') => self.double(Token::NotEquals),
                _ => self.single(Token::Less),
            },

            b'>' if self.peek(1) == Some(b'=') => self.double(Token::GreaterEquals),
            b'>' => self.single(Token::Greater),

            b'\'' | b'"' => Token::Text(self.quoted(byte)?),
            b'`' => Token::Quoted(self.quoted(b'`')?),

            b'$' => {
                self.at += 1;

                let name = self.word();

                if name.is_empty() {
                    return Err(ParseError::new(start, "a parameter needs a name after `$`"));
                }

                Token::Parameter(name)
            }

            b'0'..=b'9' => self.number()?,
            b if b.is_ascii_alphabetic() || b == b'_' || b >= 0x80 => Token::Word(self.word()),

            _ => {
                let character = self.text[start..].chars().next().expect("not at the end");

                return Err(ParseError::new(start, format!("unexpected `{character}`")));
            }
        };

        Ok(Some(Spanned {
            token,
            start,
            end: self.at,
        }))
    }


    fn single(&mut self, token: Token) -> Token {
        self.at += 1;
        token
    }


    fn double(&mut self, token: Token) -> Token {
        self.at += 2;
        token
    }


    /// Letters, digits and underscores, any Unicode letter included.
    fn word(&mut self) -> String {
        let start = self.at;

        for (offset, character) in self.text[start..].char_indices() {
            if !(character.is_alphanumeric() || character == '_') {
                self.at = start + offset;
                return self.text[start..self.at].to_string();
            }
        }

        self.at = self.bytes.len();
        self.text[start..].to_string()
    }


    /// An integer, or a float when it has a `.` or an exponent.
    fn number(&mut self) -> Result<Token, ParseError> {
        let start = self.at;
        let mut float = false;

        while let Some(byte) = self.peek(0) {
            match byte {
                b'0'..=b'9' => self.at += 1,
                b'.' if !float && self.peek(1).is_some_and(|b| b.is_ascii_digit()) => {
                    float = true;
                    self.at += 1;
                }
                b'e' | b'E'
                    if self
                        .peek(1)
                        .is_some_and(|b| b.is_ascii_digit() || b == b'-' || b == b'+') =>
                {
                    float = true;
                    self.at += 2;
                }
                _ => break,
            }
        }

        let text = &self.text[start..self.at];

        if float {
            let value = text
                .parse()
                .map_err(|_| ParseError::new(start, format!("`{text}` isn't a number")))?;

            return Ok(Token::Float(value));
        }

        let value = text
            .parse()
            .map_err(|_| ParseError::new(start, format!("`{text}` is too large for an integer")))?;

        Ok(Token::Integer(value))
    }


    /// Text between `quote`s. A quote is written doubled (`'it''s'`) or after a backslash, which also gives `\n`,
    /// `\t` and `\\`.
    fn quoted(&mut self, quote: u8) -> Result<String, ParseError> {
        let start = self.at;
        let mut out = String::new();

        self.at += 1;

        loop {
            let Some(character) = self.text[self.at..].chars().next() else {
                return Err(ParseError::new(start, "this text is never closed"));
            };

            self.at += character.len_utf8();

            match character {
                c if c as u32 == quote as u32 && self.peek(0) == Some(quote) => {
                    out.push(c);
                    self.at += 1;
                }

                c if c as u32 == quote as u32 => return Ok(out),

                '\\' => {
                    let Some(escaped) = self.text[self.at..].chars().next() else {
                        return Err(ParseError::new(start, "this text is never closed"));
                    };

                    self.at += escaped.len_utf8();

                    out.push(match escaped {
                        'n' => '\n',
                        't' => '\t',
                        'r' => '\r',
                        other => other,
                    });
                }

                c => out.push(c),
            }
        }
    }


    /// Whitespace, `// line` and `/* block */` comments.
    fn skip_space_and_comments(&mut self) -> Result<(), ParseError> {
        loop {
            match (self.peek(0), self.peek(1)) {
                (Some(b), _) if b.is_ascii_whitespace() => self.at += 1,

                (Some(b'/'), Some(b'/')) => {
                    while self.peek(0).is_some_and(|b| b != b'\n') {
                        self.at += 1;
                    }
                }

                (Some(b'/'), Some(b'*')) => {
                    let start = self.at;
                    let Some(end) = self.text[self.at + 2..].find("*/") else {
                        return Err(ParseError::new(start, "this comment is never closed"));
                    };

                    self.at += 2 + end + 2;
                }

                _ => return Ok(()),
            }
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(text: &str) -> Vec<Token> {
        tokens(text).unwrap().into_iter().map(|t| t.token).collect()
    }


    #[test]
    fn arrows_and_comparisons_are_one_token_each() {
        assert_eq!(
            kinds("-> <- - <> <= >= < >"),
            vec![
                Token::RightArrow,
                Token::LeftArrow,
                Token::Dash,
                Token::NotEquals,
                Token::LessEquals,
                Token::GreaterEquals,
                Token::Less,
                Token::Greater,
            ]
        );
    }


    #[test]
    fn numbers_text_and_parameters() {
        assert_eq!(
            kinds("42 1.5 2e3 'it''s' \"a\\nb\" $id `two words`"),
            vec![
                Token::Integer(42),
                Token::Float(1.5),
                Token::Float(2000.0),
                Token::Text("it's".to_string()),
                Token::Text("a\nb".to_string()),
                Token::Parameter("id".to_string()),
                Token::Quoted("two words".to_string()),
            ]
        );
    }


    #[test]
    fn comments_are_skipped() {
        assert_eq!(
            kinds("MATCH // a comment\n /* another */ (a)"),
            vec![
                Token::Word("MATCH".to_string()),
                Token::LeftParen,
                Token::Word("a".to_string()),
                Token::RightParen,
            ]
        );
    }


    #[test]
    fn spans_point_into_the_query() {
        let found = tokens("MATCH (ana)").unwrap();

        assert_eq!((found[2].start, found[2].end), (7, 10));
    }


    #[test]
    fn unclosed_text_says_where_it_starts() {
        let error = tokens("RETURN 'oops").unwrap_err();

        assert_eq!(error.at, 7);
    }
}
