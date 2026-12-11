//! Typing expressions: each one gets the type of the value it produces, and each operator checks its operands.
//!
//! | Expression | Operands must be | Type |
//! |---|---|---|
//! | `42`, `4.5`, `'ana'`, `TRUE`, `DATE '2024-03-05'` | | long, double, string, boolean, date |
//! | `$id` | | parameter: checked when the query runs |
//! | `a` | bound by a pattern | node or link |
//! | `a.age` | `a` a node, with `age` on at least one of its types, of one kind | that property's kind |
//! | `x = y`, `x < y`, … | comparable: two numbers, or two of one kind; `<` and `>` not on booleans; two nodes only with `=`, `<>` | boolean |
//! | `x AND y`, `x OR y`, `NOT x` | booleans | boolean |
//! | `x IS [NOT] NULL` | anything | boolean |
//! | `-x` | a number | the number's |
//! | `count(*)`, `count([DISTINCT] x)` | only in `RETURN` and `ORDER BY`, not inside another count | long |
//!
//! `NULL` and parameters pass every check: `NULL` compares with anything, and a parameter's type is only known when
//! its value arrives.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ops::Range;

use proxima_core::graph::Graph;
use proxima_core::node::NodeTypeId;
use proxima_core::property::PropertyKind;

use super::checked::{BoundVariable, CheckedExpr, Parameter, TypedExpr, ValueType, VariableId};
use super::error::{Code, TypeError};
use super::scope::Scope;
use super::warning::{Warning, WarningCode};
use crate::lexical_parser::ast::{Comparison, Expr, Literal, Name};


/// What an expression is checked against: the graph and the finished symbol table. Typing also writes down what it
/// learns along the way, in `notes`.
pub(crate) struct Cx<'a> {
    pub graph: &'a Graph,
    pub scope: &'a Scope,
    pub notes: RefCell<Notes>,
}


/// What typing learns besides types: the parameters with the type each must have, and warnings.
#[derive(Default)]
pub(crate) struct Notes {
    pub parameters: BTreeMap<String, Parameter>,
    pub warnings: Vec<Warning>,
}


impl Cx<'_> {
    /// Notes that the value of `e`, if `e` is a parameter, must be of `kind`. A parameter used where two kinds are
    /// wanted (`a.age > $x AND a.status = $x`) can't have one value for both.
    fn expect(&self, e: &TypedExpr, kind: PropertyKind) -> Result<(), TypeError> {
        let CheckedExpr::Parameter(name) = &e.expr else {
            return Ok(());
        };

        let mut notes = self.notes.borrow_mut();
        let parameter = notes
            .parameters
            .get_mut(name)
            .expect("typing a parameter writes it down first");

        match parameter.expected {
            None => parameter.expected = Some(kind),
            Some(known) if known == kind || (is_number(known) && is_number(kind)) => {}
            Some(known) => {
                return Err(TypeError::new(
                    Code::WrongType,
                    format!(
                        "`${name}` is used as a {} and as a {}; one value can't be both",
                        known.name(),
                        kind.name()
                    ),
                    Some(parameter.at.clone()),
                ));
            }
        }

        Ok(())
    }
}


/// Where an expression is, which decides whether `count` is allowed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    Filter,
    Return,
    InsideCount,
}


pub(crate) fn typed(cx: &Cx, expr: &Expr, place: Place) -> Result<TypedExpr, TypeError> {
    match expr {
        Expr::Literal(literal) => literal_type(literal, expr),

        Expr::Parameter(name) => {
            cx.notes
                .borrow_mut()
                .parameters
                .entry(name.text.clone())
                .or_insert(Parameter {
                    at: name.start..name.end,
                    expected: None,
                });

            Ok(TypedExpr {
                expr: CheckedExpr::Parameter(name.text.clone()),
                ty: ValueType::Parameter,
            })
        }

        Expr::Variable(name) => {
            let v = cx.scope.find(name)?;
            let ty = match cx.scope.variables[v].bound {
                BoundVariable::Node { .. } => ValueType::Node,
                BoundVariable::Link { .. } => ValueType::Link,
            };

            Ok(TypedExpr {
                expr: CheckedExpr::Variable(v),
                ty,
            })
        }

        Expr::Property(base, name) => {
            let Expr::Variable(variable) = base.as_ref() else {
                return Err(TypeError::new(
                    Code::WrongType,
                    "only a variable's properties can be read, like `a.age`",
                    span(expr),
                ));
            };

            property(cx, cx.scope.find(variable)?, variable, name)
        }

        Expr::Compare(left, op, right) => compare(
            cx,
            typed(cx, left, place)?,
            *op,
            typed(cx, right, place)?,
            span(expr),
        ),

        Expr::And(a, b) | Expr::Or(a, b) => {
            let a = boolean(
                cx,
                typed(cx, a, place)?,
                "AND and OR join booleans",
                span(expr),
            )?;
            let b = boolean(
                cx,
                typed(cx, b, place)?,
                "AND and OR join booleans",
                span(expr),
            )?;
            let joined = match expr {
                Expr::And(..) => CheckedExpr::And(Box::new(a), Box::new(b)),
                _ => CheckedExpr::Or(Box::new(a), Box::new(b)),
            };

            Ok(bool_expr(joined))
        }

        Expr::Not(e) => {
            let e = boolean(cx, typed(cx, e, place)?, "NOT takes a boolean", span(expr))?;

            Ok(bool_expr(CheckedExpr::Not(Box::new(e))))
        }

        Expr::IsNull { expr: e, negated } => Ok(bool_expr(CheckedExpr::IsNull {
            expr: Box::new(typed(cx, e, place)?),
            negated: *negated,
        })),

        Expr::Negate(e) => {
            let e = typed(cx, e, place)?;
            let numeric = match e.ty {
                ValueType::Scalar(kind) => is_number(kind),
                ValueType::Null | ValueType::Parameter => true,
                ValueType::Node | ValueType::Link => false,
            };

            if !numeric {
                return Err(TypeError::new(
                    Code::WrongType,
                    format!("`-` takes a number, not {}", described(e.ty)),
                    span(expr),
                ));
            }

            cx.expect(&e, PropertyKind::Double)?;

            let ty = e.ty;

            Ok(TypedExpr {
                expr: CheckedExpr::Negate(Box::new(e)),
                ty,
            })
        }

        Expr::Call {
            name,
            distinct,
            star,
            args,
        } => count(cx, expr, name, *distinct, *star, args, place),
    }
}


/// `variable.name`: the property's kind on the types `variable` can be. The primary key column counts as a property.
pub(crate) fn property(
    cx: &Cx,
    v: VariableId,
    variable: &Name,
    name: &Name,
) -> Result<TypedExpr, TypeError> {
    let at = Some(variable.start..name.end);
    let types = match &cx.scope.variables[v].bound {
        BoundVariable::Node { types } => types,
        BoundVariable::Link { .. } => {
            return Err(TypeError::new(
                Code::LinkProperty,
                format!(
                    "`{}` is a link, and links have no properties",
                    variable.text
                ),
                at,
            ));
        }
    };

    let kinds: Vec<(NodeTypeId, PropertyKind)> = types
        .iter()
        .filter_map(|&t| kind_on(cx.graph, t, &name.text).map(|kind| (t, kind)))
        .collect();

    let type_name = |t: NodeTypeId| cx.graph.node_types[t].name.as_str();

    let Some(&(first_type, kind)) = kinds.first() else {
        let names: Vec<&str> = types.iter().map(|&t| type_name(t)).collect();

        return Err(TypeError::new(
            Code::UnknownProperty,
            format!(
                "`{}` ({}) has no property `{}`",
                variable.text,
                names.join(" or "),
                name.text
            ),
            at,
        ));
    };

    if let Some(&(other_type, other)) = kinds.iter().find(|(_, k)| *k != kind) {
        return Err(TypeError::new(
            Code::WrongType,
            format!(
                "`{}` is a {} on {} but a {} on {}",
                name.text,
                kind.name(),
                type_name(first_type),
                other.name(),
                type_name(other_type)
            ),
            at,
        ));
    }

    Ok(TypedExpr {
        expr: CheckedExpr::Property {
            variable: v,
            name: name.text.clone(),
        },
        ty: ValueType::Scalar(kind),
    })
}


/// `left op right`, when the two are comparable. A parameter compared with a value takes that value's kind.
pub(crate) fn compare(
    cx: &Cx,
    left: TypedExpr,
    op: Comparison,
    right: TypedExpr,
    at: Option<Range<usize>>,
) -> Result<TypedExpr, TypeError> {
    let ordering = !matches!(op, Comparison::Equal | Comparison::NotEqual);

    let comparable = match (left.ty, right.ty) {
        (ValueType::Null | ValueType::Parameter, _)
        | (_, ValueType::Null | ValueType::Parameter) => true,
        (ValueType::Scalar(a), ValueType::Scalar(b)) => {
            let same = a == b || (is_number(a) && is_number(b));

            same && !(ordering && a == PropertyKind::Boolean)
        }
        (ValueType::Node, ValueType::Node) | (ValueType::Link, ValueType::Link) => !ordering,
        _ => false,
    };

    if !comparable {
        return Err(TypeError::new(
            Code::WrongType,
            format!(
                "{} can't be compared with {}{}",
                described(left.ty),
                described(right.ty),
                if ordering { " that way" } else { "" }
            ),
            at,
        ));
    }

    if let (ValueType::Scalar(kind), _) | (_, ValueType::Scalar(kind)) = (left.ty, right.ty) {
        cx.expect(&left, kind)?;
        cx.expect(&right, kind)?;
    }

    if left.ty == ValueType::Null || right.ty == ValueType::Null {
        cx.notes.borrow_mut().warnings.push(Warning::new(
            WarningCode::ComparedWithNull,
            "a comparison with NULL is never true; use IS NULL or IS NOT NULL",
            at,
        ));
    }

    Ok(bool_expr(CheckedExpr::Compare(
        Box::new(left),
        op,
        Box::new(right),
    )))
}


/// `e`, when it's a boolean. A parameter here must be a boolean.
pub(crate) fn boolean(
    cx: &Cx,
    e: TypedExpr,
    rule: &str,
    at: Option<Range<usize>>,
) -> Result<TypedExpr, TypeError> {
    cx.expect(&e, PropertyKind::Boolean)?;

    match e.ty {
        ValueType::Scalar(PropertyKind::Boolean) | ValueType::Null | ValueType::Parameter => Ok(e),
        other => Err(TypeError::new(
            Code::WrongType,
            format!("{rule}, not {}", described(other)),
            at,
        )),
    }
}


fn count(
    cx: &Cx,
    expr: &Expr,
    name: &Name,
    distinct: bool,
    star: bool,
    args: &[Expr],
    place: Place,
) -> Result<TypedExpr, TypeError> {
    let at = Some(name.start..name.end);

    if !name.text.eq_ignore_ascii_case("count") {
        return Err(TypeError::new(
            Code::UnknownFunction,
            format!(
                "there's no function `{}`; `count` is the only one so far",
                name.text
            ),
            at,
        ));
    }

    match place {
        Place::Filter => {
            return Err(TypeError::new(
                Code::AggregateOutOfPlace,
                "`count` counts the matches, so it can't decide which rows match: use it in RETURN or ORDER BY",
                at,
            ));
        }
        Place::InsideCount => {
            return Err(TypeError::new(
                Code::AggregateOutOfPlace,
                "`count` can't be inside another `count`",
                at,
            ));
        }
        Place::Return => {}
    }

    let arg = match (star, args) {
        (true, _) => None,
        (false, [arg]) => Some(Box::new(typed(cx, arg, Place::InsideCount)?)),
        (false, _) => {
            return Err(TypeError::new(
                Code::WrongType,
                "`count` takes one value, or `*`",
                span(expr),
            ));
        }
    };

    Ok(TypedExpr {
        expr: CheckedExpr::Count { arg, distinct },
        ty: ValueType::Scalar(PropertyKind::Long),
    })
}


fn literal_type(literal: &Literal, expr: &Expr) -> Result<TypedExpr, TypeError> {
    let kind = match literal {
        Literal::Integer(_) => PropertyKind::Long,
        Literal::Float(_) => PropertyKind::Double,
        Literal::Text(_) => PropertyKind::String,
        Literal::Boolean(_) => PropertyKind::Boolean,
        Literal::Date(text) if is_date(text) => PropertyKind::Date,
        Literal::Timestamp(text) if is_timestamp(text) => PropertyKind::Timestamp,
        Literal::Date(text) | Literal::Timestamp(text) => {
            return Err(TypeError::new(
                Code::WrongType,
                format!(
                    "`{text}` isn't a date: write it like '2024-03-05', or '2024-03-05T10:00:00Z' for a timestamp"
                ),
                span(expr),
            ));
        }
        Literal::Null => {
            return Ok(TypedExpr {
                expr: CheckedExpr::Literal(Literal::Null),
                ty: ValueType::Null,
            });
        }
    };

    Ok(TypedExpr {
        expr: CheckedExpr::Literal(literal.clone()),
        ty: ValueType::Scalar(kind),
    })
}


/// The kind of property `name` on node type `t`, if it has one; its primary key column counts.
fn kind_on(graph: &Graph, t: NodeTypeId, name: &str) -> Option<PropertyKind> {
    let node_type = &graph.node_types[t];

    if node_type.primary_key_column == name {
        return Some(node_type.key.kind);
    }

    node_type
        .properties
        .iter()
        .find(|p| p.name == name)
        .map(|p| p.kind)
}


/// `YYYY-MM-DD`, with a month and day that can exist.
pub(crate) fn is_date(text: &str) -> bool {
    let b = text.as_bytes();
    let digits = |r: Range<usize>| b[r].iter().all(u8::is_ascii_digit);

    if b.len() != 10
        || b[4] != b'-'
        || b[7] != b'-'
        || !digits(0..4)
        || !digits(5..7)
        || !digits(8..10)
    {
        return false;
    }

    let month: u32 = text[5..7].parse().unwrap_or(0);
    let day: u32 = text[8..10].parse().unwrap_or(0);

    (1..=12).contains(&month) && (1..=31).contains(&day)
}


/// A date, then `T` or a space, then the time.
pub(crate) fn is_timestamp(text: &str) -> bool {
    text.len() > 11 && is_date(&text[..10]) && matches!(text.as_bytes()[10], b'T' | b' ')
}


pub(crate) fn is_number(kind: PropertyKind) -> bool {
    matches!(
        kind,
        PropertyKind::Integer | PropertyKind::Long | PropertyKind::Double
    )
}


fn bool_expr(expr: CheckedExpr) -> TypedExpr {
    TypedExpr {
        expr,
        ty: ValueType::Scalar(PropertyKind::Boolean),
    }
}


fn described(ty: ValueType) -> String {
    match ty {
        ValueType::Scalar(kind) => format!("a {}", kind.name()),
        ValueType::Node => "a node".to_string(),
        ValueType::Link => "a link".to_string(),
        ValueType::Null => "NULL".to_string(),
        ValueType::Parameter => "a parameter".to_string(),
    }
}


/// The bytes an expression covers, from the names in it; `None` when it has none (only literals).
pub(crate) fn span(expr: &Expr) -> Option<Range<usize>> {
    let mut names = Vec::new();

    names_in(expr, &mut names);

    let start = names.iter().map(|n| n.start).min()?;
    let end = names.iter().map(|n| n.end).max()?;

    Some(start..end)
}


fn names_in<'e>(expr: &'e Expr, out: &mut Vec<&'e Name>) {
    match expr {
        Expr::Literal(_) => {}
        Expr::Parameter(name) | Expr::Variable(name) => out.push(name),
        Expr::Property(base, name) => {
            names_in(base, out);
            out.push(name);
        }
        Expr::Compare(a, _, b) | Expr::And(a, b) | Expr::Or(a, b) => {
            names_in(a, out);
            names_in(b, out);
        }
        Expr::Not(e) | Expr::Negate(e) | Expr::IsNull { expr: e, .. } => names_in(e, out),
        Expr::Call { name, args, .. } => {
            out.push(name);

            for arg in args {
                names_in(arg, out);
            }
        }
    }
}
