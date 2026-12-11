//! Tokens to a syntax tree, by recursive descent: one function per part of the grammar, each consuming its tokens.
//!
//! ```text
//! query      = match+ return
//! match      = MATCH pattern {"," pattern} [WHERE expr]
//! pattern    = [name "="] [search] path
//! search     = ANY SHORTEST | ALL SHORTEST | SHORTEST integer | ANY | ALL
//! path       = (node | link | group)+
//! node       = "(" [name] [labels] [properties] [WHERE expr] ")"
//! link       = "-[" filler "]->" | "<-[" filler "]-" | "-[" filler "]-" | "<-[" filler "]->" | "->" | "<-" | "-"
//!              then [quantifier]
//! group      = "(" path [WHERE expr] ")" [quantifier]
//! labels     = (":" | IS) label {"|" label}, with "&", "!", "%" and parentheses
//! quantifier = "{" m "," n "}" | "{" n "}" | "{" m ",}" | "{," n "}" | "*" | "+"
//! return     = RETURN [DISTINCT] expr [AS name] {"," …} [ORDER BY expr [ASC|DESC] {"," …}] [OFFSET n] [LIMIT n]
//! expr       = OR over AND over NOT over a comparison or IS [NOT] NULL, over -x, x.property, literals, $parameters,
//!              names, calls (count(*), count(DISTINCT b)) and parentheses
//! ```
//!
//! Keywords are case-insensitive. A word that is a keyword can't be a variable unless it's backquoted.

use super::ast::*;
use super::error::ParseError;
use super::lexer::tokens;
use super::token::{Spanned, Token};

/// Words that start or continue a clause, so they're never read as a variable.
const KEYWORDS: &[&str] = &[
    "MATCH",
    "WHERE",
    "RETURN",
    "AND",
    "OR",
    "NOT",
    "IS",
    "NULL",
    "TRUE",
    "FALSE",
    "AS",
    "ORDER",
    "BY",
    "LIMIT",
    "OFFSET",
    "SKIP",
    "DISTINCT",
    "ASC",
    "ASCENDING",
    "DESC",
    "DESCENDING",
    "ANY",
    "ALL",
    "SHORTEST",
    "DATE",
    "TIMESTAMP",
];


/// Parses a whole query.
pub fn parse(text: &str) -> Result<Query, ParseError> {
    let mut parser = Parser {
        tokens: tokens(text)?,
        at: 0,
        end: text.len(),
    };

    let query = parser.query()?;

    if let Some(extra) = parser.tokens.get(parser.at) {
        return Err(ParseError::new(
            extra.start,
            "expected the query to end here",
        ));
    }

    Ok(query)
}


struct Parser {
    tokens: Vec<Spanned>,
    at: usize,
    /// The query's length: where an error at the very end points.
    end: usize,
}


impl Parser {
    // ------------------------------------------------------------ tokens

    fn peek(&self) -> Option<&Token> {
        self.peek_at(0)
    }


    fn peek_at(&self, ahead: usize) -> Option<&Token> {
        self.tokens.get(self.at + ahead).map(|t| &t.token)
    }


    /// Where the next token starts, or the end of the query.
    fn position(&self) -> usize {
        self.tokens.get(self.at).map_or(self.end, |t| t.start)
    }


    /// Where the last consumed token ends.
    fn last_end(&self) -> usize {
        self.at
            .checked_sub(1)
            .and_then(|i| self.tokens.get(i))
            .map_or(0, |t| t.end)
    }


    fn advance(&mut self) -> Option<Spanned> {
        let token = self.tokens.get(self.at).cloned();

        self.at += 1;

        token
    }


    /// Consumes `token` if it's next.
    fn eat(&mut self, token: &Token) -> bool {
        if self.peek() != Some(token) {
            return false;
        }

        self.at += 1;

        true
    }


    fn expect(&mut self, token: &Token, what: &str) -> Result<(), ParseError> {
        if self.eat(token) {
            return Ok(());
        }

        Err(self.error(format!("expected {what}")))
    }


    fn error(&self, message: impl Into<String>) -> ParseError {
        ParseError::new(self.position(), message)
    }


    /// Whether the token `ahead` is the keyword `word`.
    fn is_keyword_at(&self, ahead: usize, word: &str) -> bool {
        matches!(self.peek_at(ahead), Some(Token::Word(w)) if w.eq_ignore_ascii_case(word))
    }


    /// Consumes the keyword `word` if it's next.
    fn keyword(&mut self, word: &str) -> bool {
        if !self.is_keyword_at(0, word) {
            return false;
        }

        self.at += 1;

        true
    }


    fn expect_keyword(&mut self, word: &str) -> Result<(), ParseError> {
        if self.keyword(word) {
            return Ok(());
        }

        Err(self.error(format!("expected `{word}`")))
    }


    /// The next token as a name, if it is one: a word that isn't a keyword, or a backquoted word.
    fn name(&mut self) -> Option<Name> {
        let spanned = self.tokens.get(self.at)?;

        let text = match &spanned.token {
            Token::Word(w) if !KEYWORDS.iter().any(|k| w.eq_ignore_ascii_case(k)) => w.clone(),
            Token::Quoted(q) => q.clone(),
            _ => return None,
        };

        let name = Name {
            text,
            start: spanned.start,
            end: spanned.end,
        };

        self.at += 1;

        Some(name)
    }


    fn expect_name(&mut self, what: &str) -> Result<Name, ParseError> {
        self.name()
            .ok_or_else(|| self.error(format!("expected {what}")))
    }


    fn integer(&mut self, what: &str) -> Result<u64, ParseError> {
        match self.peek() {
            Some(&Token::Integer(n)) if n >= 0 => {
                self.at += 1;
                Ok(n as u64)
            }
            _ => Err(self.error(format!("expected {what}, a whole number"))),
        }
    }


    // ------------------------------------------------------------ clauses

    fn query(&mut self) -> Result<Query, ParseError> {
        let mut matches = Vec::new();

        while self.keyword("MATCH") {
            matches.push(self.match_clause()?);
        }

        if matches.is_empty() {
            return Err(self.error("a query starts with `MATCH`"));
        }

        let returns = self.return_clause()?;

        Ok(Query { matches, returns })
    }


    fn match_clause(&mut self) -> Result<Match, ParseError> {
        let mut patterns = vec![self.path_pattern()?];

        while self.eat(&Token::Comma) {
            patterns.push(self.path_pattern()?);
        }

        let filter = if self.keyword("WHERE") {
            Some(self.expr()?)
        } else {
            None
        };

        Ok(Match { patterns, filter })
    }


    fn return_clause(&mut self) -> Result<Return, ParseError> {
        self.expect_keyword("RETURN")?;

        let distinct = self.keyword("DISTINCT");
        let mut items = vec![self.return_item()?];

        while self.eat(&Token::Comma) {
            items.push(self.return_item()?);
        }

        let mut order = Vec::new();

        if self.keyword("ORDER") {
            self.expect_keyword("BY")?;

            loop {
                order.push(self.order_item()?);

                if !self.eat(&Token::Comma) {
                    break;
                }
            }
        }

        let offset = if self.keyword("OFFSET") || self.keyword("SKIP") {
            Some(self.integer("how many rows to skip")?)
        } else {
            None
        };

        let limit = if self.keyword("LIMIT") {
            Some(self.integer("how many rows to return")?)
        } else {
            None
        };

        Ok(Return {
            distinct,
            items,
            order,
            offset,
            limit,
        })
    }


    fn return_item(&mut self) -> Result<ReturnItem, ParseError> {
        let expr = self.expr()?;

        let alias = if self.keyword("AS") {
            Some(self.expect_name("a name after `AS`")?)
        } else {
            None
        };

        Ok(ReturnItem { expr, alias })
    }


    fn order_item(&mut self) -> Result<OrderItem, ParseError> {
        let expr = self.expr()?;
        let descending = self.keyword("DESC") || self.keyword("DESCENDING");

        if !descending {
            let _ascending = self.keyword("ASC") || self.keyword("ASCENDING");
        }

        Ok(OrderItem { expr, descending })
    }


    // ------------------------------------------------------------ patterns

    fn path_pattern(&mut self) -> Result<PathPattern, ParseError> {
        let variable = if self.peek_at(1) == Some(&Token::Equals) {
            Some(self.expect_name("the path's name")?)
        } else {
            None
        };

        if variable.is_some() {
            self.expect(&Token::Equals, "`=`")?;
        }

        let search = self.search()?;
        let path = self.path()?;

        Ok(PathPattern {
            variable,
            search,
            path,
        })
    }


    fn search(&mut self) -> Result<Option<Search>, ParseError> {
        if self.is_keyword_at(0, "ANY") && self.is_keyword_at(1, "SHORTEST") {
            self.at += 2;
            return Ok(Some(Search::AnyShortest));
        }

        if self.is_keyword_at(0, "ALL") && self.is_keyword_at(1, "SHORTEST") {
            self.at += 2;
            return Ok(Some(Search::AllShortest));
        }

        if self.keyword("SHORTEST") {
            return Ok(Some(Search::Shortest(
                self.integer("how many shortest paths")?,
            )));
        }

        if self.keyword("ANY") {
            return Ok(Some(Search::Any));
        }

        if self.keyword("ALL") {
            return Ok(Some(Search::All));
        }

        Ok(None)
    }


    /// Node patterns, link patterns and groups, as long as one follows.
    fn path(&mut self) -> Result<Path, ParseError> {
        let mut elements = Vec::new();

        loop {
            let element = match self.peek() {
                Some(Token::LeftParen) if self.peek_at(1) == Some(&Token::LeftParen) => {
                    Element::Group(self.group()?)
                }
                Some(Token::LeftParen) => Element::Node(self.node()?),
                Some(Token::Dash | Token::RightArrow | Token::LeftArrow) => {
                    Element::Link(self.link()?)
                }
                _ => break,
            };

            elements.push(element);
        }

        if elements.is_empty() {
            return Err(self.error("expected a path pattern, starting with a node: `(a)`"));
        }

        Ok(Path { elements })
    }


    fn node(&mut self) -> Result<NodePattern, ParseError> {
        let start = self.position();

        self.expect(&Token::LeftParen, "`(`")?;

        let (variable, labels, properties, filter) = self.filler()?;

        self.expect(&Token::RightParen, "`)` to close the node pattern")?;

        Ok(NodePattern {
            variable,
            labels,
            properties,
            filter,
            start,
            end: self.last_end(),
        })
    }


    fn link(&mut self) -> Result<LinkPattern, ParseError> {
        let start = self.position();
        let opened_left = self.peek() == Some(&Token::LeftArrow);

        self.advance();

        // The abbreviations: `->`, `<-` and `-` with no brackets.
        if !self.eat(&Token::LeftBracket) {
            let direction = match self.tokens[self.at - 1].token {
                Token::RightArrow => Direction::Right,
                Token::LeftArrow => Direction::Left,
                _ => Direction::Either,
            };

            return Ok(LinkPattern {
                variable: None,
                labels: None,
                properties: Vec::new(),
                filter: None,
                direction,
                quantifier: self.quantifier()?,
                start,
                end: self.last_end(),
            });
        }

        let (variable, labels, properties, filter) = self.filler()?;

        self.expect(&Token::RightBracket, "`]` to close the link pattern")?;

        let closed_right = match self.peek() {
            Some(Token::RightArrow) => true,
            Some(Token::Dash) => false,
            _ => return Err(self.error("expected `->` or `-` after the link pattern")),
        };

        self.advance();

        let direction = match (opened_left, closed_right) {
            (false, true) => Direction::Right,
            (true, false) => Direction::Left,
            _ => Direction::Either,
        };

        Ok(LinkPattern {
            variable,
            labels,
            properties,
            filter,
            direction,
            quantifier: self.quantifier()?,
            start,
            end: self.last_end(),
        })
    }


    fn group(&mut self) -> Result<Group, ParseError> {
        let start = self.position();

        self.expect(&Token::LeftParen, "`(`")?;

        let path = self.path()?;

        let filter = if self.keyword("WHERE") {
            Some(self.expr()?)
        } else {
            None
        };

        self.expect(&Token::RightParen, "`)` to close the group")?;

        Ok(Group {
            path,
            filter,
            quantifier: self.quantifier()?,
            start,
            end: self.last_end(),
        })
    }


    /// What a node or link pattern holds between its brackets: `a:User {status: 'active'} WHERE a.spent > 100`.
    #[allow(clippy::type_complexity)]
    fn filler(
        &mut self,
    ) -> Result<
        (
            Option<Name>,
            Option<LabelExpr>,
            Vec<(Name, Expr)>,
            Option<Expr>,
        ),
        ParseError,
    > {
        let variable = self.name();

        let labels = if self.eat(&Token::Colon) || self.keyword("IS") {
            Some(self.label_or()?)
        } else {
            None
        };

        let properties = if self.peek() == Some(&Token::LeftBrace) {
            self.properties()?
        } else {
            Vec::new()
        };

        let filter = if self.keyword("WHERE") {
            Some(self.expr()?)
        } else {
            None
        };

        Ok((variable, labels, properties, filter))
    }


    /// `{name: expr, …}`
    fn properties(&mut self) -> Result<Vec<(Name, Expr)>, ParseError> {
        self.expect(&Token::LeftBrace, "`{`")?;

        let mut out = Vec::new();

        if self.eat(&Token::RightBrace) {
            return Ok(out);
        }

        loop {
            let name = self.expect_name("a property name")?;

            self.expect(&Token::Colon, "`:` after the property name")?;
            out.push((name, self.expr()?));

            if self.eat(&Token::RightBrace) {
                return Ok(out);
            }

            self.expect(&Token::Comma, "`,` or `}`")?;
        }
    }


    fn quantifier(&mut self) -> Result<Option<Quantifier>, ParseError> {
        if self.eat(&Token::Star) {
            return Ok(Some(Quantifier { min: 0, max: None }));
        }

        if self.eat(&Token::Plus) {
            return Ok(Some(Quantifier { min: 1, max: None }));
        }

        if !self.eat(&Token::LeftBrace) {
            return Ok(None);
        }

        let min = if self.peek() == Some(&Token::Comma) {
            0
        } else {
            self.integer("the least number of repeats")?
        };

        let max = if self.eat(&Token::Comma) {
            match self.peek() {
                Some(Token::Integer(_)) => Some(self.integer("the most repeats")?),
                _ => None,
            }
        } else {
            Some(min)
        };

        self.expect(&Token::RightBrace, "`}` to close the repeat")?;

        if let Some(max) = max
            && max < min
        {
            return Err(self.error(format!(
                "a repeat of {min} to {max}: the most is less than the least"
            )));
        }

        Ok(Some(Quantifier { min, max }))
    }


    // ------------------------------------------------------------ labels

    fn label_or(&mut self) -> Result<LabelExpr, ParseError> {
        let mut options = vec![self.label_and()?];

        while self.eat(&Token::Bar) {
            options.push(self.label_and()?);
        }

        Ok(one_or(options, LabelExpr::Or))
    }


    fn label_and(&mut self) -> Result<LabelExpr, ParseError> {
        let mut all = vec![self.label_not()?];

        while self.eat(&Token::Ampersand) {
            all.push(self.label_not()?);
        }

        Ok(one_or(all, LabelExpr::And))
    }


    fn label_not(&mut self) -> Result<LabelExpr, ParseError> {
        if self.eat(&Token::Exclamation) {
            return Ok(LabelExpr::Not(Box::new(self.label_not()?)));
        }

        if self.eat(&Token::Percent) {
            return Ok(LabelExpr::Any);
        }

        if self.eat(&Token::LeftParen) {
            let inner = self.label_or()?;

            self.expect(&Token::RightParen, "`)` to close the label expression")?;

            return Ok(inner);
        }

        Ok(LabelExpr::Label(self.expect_name("a label")?))
    }


    // ------------------------------------------------------------ expressions

    fn expr(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.and()?;

        while self.keyword("OR") {
            left = Expr::Or(Box::new(left), Box::new(self.and()?));
        }

        Ok(left)
    }


    fn and(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.not()?;

        while self.keyword("AND") {
            left = Expr::And(Box::new(left), Box::new(self.not()?));
        }

        Ok(left)
    }


    fn not(&mut self) -> Result<Expr, ParseError> {
        if self.keyword("NOT") {
            return Ok(Expr::Not(Box::new(self.not()?)));
        }

        self.comparison()
    }


    fn comparison(&mut self) -> Result<Expr, ParseError> {
        let left = self.unary()?;

        if self.keyword("IS") {
            let negated = self.keyword("NOT");

            self.expect_keyword("NULL")?;

            return Ok(Expr::IsNull {
                expr: Box::new(left),
                negated,
            });
        }

        let comparison = match self.peek() {
            Some(Token::Equals) => Comparison::Equal,
            Some(Token::NotEquals) => Comparison::NotEqual,
            Some(Token::Less) => Comparison::Less,
            Some(Token::LessEquals) => Comparison::LessOrEqual,
            Some(Token::Greater) => Comparison::Greater,
            Some(Token::GreaterEquals) => Comparison::GreaterOrEqual,
            _ => return Ok(left),
        };

        self.advance();

        Ok(Expr::Compare(
            Box::new(left),
            comparison,
            Box::new(self.unary()?),
        ))
    }


    fn unary(&mut self) -> Result<Expr, ParseError> {
        if self.eat(&Token::Dash) {
            return Ok(Expr::Negate(Box::new(self.unary()?)));
        }

        let mut expr = self.primary()?;

        while self.eat(&Token::Dot) {
            expr = Expr::Property(
                Box::new(expr),
                self.expect_name("a property name after `.`")?,
            );
        }

        Ok(expr)
    }


    fn primary(&mut self) -> Result<Expr, ParseError> {
        let Some(spanned) = self.tokens.get(self.at).cloned() else {
            return Err(self.error("expected a value"));
        };

        let literal = match &spanned.token {
            Token::Integer(n) => Some(Literal::Integer(*n)),
            Token::Float(f) => Some(Literal::Float(*f)),
            Token::Text(t) => Some(Literal::Text(t.clone())),
            Token::Word(w) if w.eq_ignore_ascii_case("TRUE") => Some(Literal::Boolean(true)),
            Token::Word(w) if w.eq_ignore_ascii_case("FALSE") => Some(Literal::Boolean(false)),
            Token::Word(w) if w.eq_ignore_ascii_case("NULL") => Some(Literal::Null),
            _ => None,
        };

        if let Some(literal) = literal {
            self.at += 1;
            return Ok(Expr::Literal(literal));
        }

        for (word, make) in [
            ("DATE", Literal::Date as fn(String) -> Literal),
            ("TIMESTAMP", Literal::Timestamp),
        ] {
            if self.keyword(word) {
                let Some(Token::Text(text)) = self.peek().cloned() else {
                    return Err(self.error(format!(
                        "expected the {} as text: {word} '…'",
                        word.to_lowercase()
                    )));
                };

                self.at += 1;
                return Ok(Expr::Literal(make(text)));
            }
        }

        if let Token::Parameter(name) = &spanned.token {
            self.at += 1;

            return Ok(Expr::Parameter(Name {
                text: name.clone(),
                start: spanned.start,
                end: spanned.end,
            }));
        }

        if self.eat(&Token::LeftParen) {
            let inner = self.expr()?;

            self.expect(&Token::RightParen, "`)`")?;

            return Ok(inner);
        }

        let Some(name) = self.name() else {
            return Err(self.error("expected a value: a name, a number, text, `$parameter` or `(`"));
        };

        if self.peek() == Some(&Token::LeftParen) {
            return self.call(name);
        }

        Ok(Expr::Variable(name))
    }


    /// `name(…)`: `count(*)`, `count(DISTINCT b)`, `lower(b.name)`.
    fn call(&mut self, name: Name) -> Result<Expr, ParseError> {
        self.expect(&Token::LeftParen, "`(`")?;

        if self.eat(&Token::Star) {
            self.expect(&Token::RightParen, "`)` after `*`")?;

            return Ok(Expr::Call {
                name,
                distinct: false,
                star: true,
                args: Vec::new(),
            });
        }

        let distinct = self.keyword("DISTINCT");
        let mut args = Vec::new();

        if !self.eat(&Token::RightParen) {
            loop {
                args.push(self.expr()?);

                if self.eat(&Token::RightParen) {
                    break;
                }

                self.expect(&Token::Comma, "`,` or `)`")?;
            }
        }

        Ok(Expr::Call {
            name,
            distinct,
            star: false,
            args,
        })
    }
}


/// One item as itself, several combined with `make`.
fn one_or(mut items: Vec<LabelExpr>, make: fn(Vec<LabelExpr>) -> LabelExpr) -> LabelExpr {
    if items.len() == 1 {
        return items.remove(0);
    }

    make(items)
}
