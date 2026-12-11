//! The syntax tree: what the query says, before anything checks it against a schema.
//!
//! Names stay text here, with the byte range they came from; the binder resolves them to node and link types and
//! reports unknown ones at that range.

use serde::Serialize;

/// A name as written, and where.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Name {
    pub text: String,
    pub start: usize,
    pub end: usize,
}


/// `MATCH … [WHERE …] RETURN …`
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Query {
    pub matches: Vec<Match>,
    pub returns: Return,
}


/// One `MATCH`: one or more comma-separated path patterns, and an optional `WHERE` over all of them.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Match {
    pub patterns: Vec<PathPattern>,
    pub filter: Option<Expr>,
}


/// `[p =] [search] path`
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PathPattern {
    pub variable: Option<Name>,
    pub search: Option<Search>,
    pub path: Path,
}


/// Which paths a pattern keeps, written before it: `ANY SHORTEST (a)-[]->{1,6}(b)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Search {
    /// `ANY`: one path per pair of ends.
    Any,
    /// `ANY SHORTEST`: one shortest path per pair of ends.
    AnyShortest,
    /// `ALL SHORTEST`: every shortest path per pair of ends.
    AllShortest,
    /// `SHORTEST k`: the k shortest paths per pair of ends.
    Shortest(u64),
    /// `ALL`: every path, the default when nothing is written.
    All,
}


/// A path: node and link patterns in a row, starting and ending with a node, with groups where a part repeats.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Path {
    pub elements: Vec<Element>,
}


#[derive(Clone, Debug, PartialEq, Serialize)]
pub enum Element {
    Node(NodePattern),
    Link(LinkPattern),
    /// `((a)-[:FOLLOWS]->(b) WHERE …){1,4}`: a parenthesised part of the path, with its own filter and repeat.
    Group(Group),
}


/// `(n:User {status: 'active'} WHERE n.spent > 100)`
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NodePattern {
    pub variable: Option<Name>,
    pub labels: Option<LabelExpr>,
    pub properties: Vec<(Name, Expr)>,
    pub filter: Option<Expr>,
    pub start: usize,
    pub end: usize,
}


/// `-[r:FOLLOWS {since: 2020} WHERE …]->{1,4}`, or an abbreviation: `->`, `<-`, `-`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LinkPattern {
    pub variable: Option<Name>,
    pub labels: Option<LabelExpr>,
    pub properties: Vec<(Name, Expr)>,
    pub filter: Option<Expr>,
    pub direction: Direction,
    pub quantifier: Option<Quantifier>,
    pub start: usize,
    pub end: usize,
}


/// The way a link pattern points, read left to right.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Direction {
    /// `-[]->`
    Right,
    /// `<-[]-`
    Left,
    /// `-[]-`
    Either,
}


#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Group {
    pub path: Path,
    pub filter: Option<Expr>,
    pub quantifier: Option<Quantifier>,
    pub start: usize,
    pub end: usize,
}


/// Which labels match: `:User`, `:FOLLOWS|LIKES`, `:A&B`, `:!Banned`, `:%` (any).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub enum LabelExpr {
    Label(Name),
    /// `%`: any label.
    Any,
    Or(Vec<LabelExpr>),
    And(Vec<LabelExpr>),
    Not(Box<LabelExpr>),
}


/// How many times a link or group repeats: `{m,n}`, `{n}`, `{m,}`, `*` (`{0,}`), `+` (`{1,}`). `max` is `None`
/// when unbounded; the binder decides whether that's allowed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Quantifier {
    pub min: u64,
    pub max: Option<u64>,
}


#[derive(Clone, Debug, PartialEq, Serialize)]
pub enum Expr {
    Literal(Literal),
    /// `$name`
    Parameter(Name),
    /// A bound variable: `a`.
    Variable(Name),
    /// `a.status`
    Property(Box<Expr>, Name),
    Compare(Box<Expr>, Comparison, Box<Expr>),
    And(Box<Expr>, Box<Expr>),
    Or(Box<Expr>, Box<Expr>),
    Not(Box<Expr>),
    /// `x IS NULL`, or `x IS NOT NULL` when `negated`.
    IsNull {
        expr: Box<Expr>,
        negated: bool,
    },
    /// `count(*)`, `count(DISTINCT b)`, `lower(b.name)`: `args` is empty for `*`.
    Call {
        name: Name,
        distinct: bool,
        star: bool,
        args: Vec<Expr>,
    },
    /// `-x`
    Negate(Box<Expr>),
}


#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Comparison {
    Equal,
    NotEqual,
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
}


#[derive(Clone, Debug, PartialEq, Serialize)]
pub enum Literal {
    Integer(i64),
    Float(f64),
    Text(String),
    Boolean(bool),
    Null,
    /// `DATE '2024-03-05'`, kept as written for the binder to check.
    Date(String),
    /// `TIMESTAMP '2024-03-05T10:00:00Z'`
    Timestamp(String),
}


/// `RETURN [DISTINCT] item [AS name], … [ORDER BY …] [OFFSET n] [LIMIT n]`
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Return {
    pub distinct: bool,
    pub items: Vec<ReturnItem>,
    pub order: Vec<OrderItem>,
    pub offset: Option<u64>,
    pub limit: Option<u64>,
}


#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ReturnItem {
    pub expr: Expr,
    pub alias: Option<Name>,
}


#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OrderItem {
    pub expr: Expr,
    pub descending: bool,
}
