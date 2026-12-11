//! The type checker: the syntax tree and the graph in, a `CheckedQuery` or the first rule broken out.
//!
//! It walks the query in four steps, so each step sees everything the earlier ones learned:
//!
//! 1. **Patterns.** Every node and link pattern of every `MATCH`, in the order written. Each node pattern declares a
//!    variable (or narrows the one its name already has) with the types its labels allow; each link pattern resolves
//!    its link types, direction and repeat. Conditions (`WHERE`, `{property: value}`) are only collected here, since
//!    a `WHERE` can name a variable a later pattern declares.
//! 2. **Narrowing** (`narrow`): node types and link types, until every hop agrees with its ends.
//! 3. **Conditions**, typed against the finished variables: each must be a boolean.
//! 4. **`RETURN` and `ORDER BY`**: each column typed and named, `count` allowed here only.

use std::ops::Range;

use proxima_core::graph::Graph;
use proxima_core::link::{Direction, LinkTypeId};
use proxima_core::node::NodeTypeId;

use super::checked::{
    CheckedOrder, CheckedPath, CheckedQuery, CheckedReturn, Hop, OrderKey, TypedExpr, VariableId,
};
use super::error::{Code, TypeError};
use super::expr::{self, Cx, Place};
use super::narrow::narrow;
use super::scope::Scope;
use crate::lexical_parser::ast::{
    self, Comparison, Element, Expr, LabelExpr, LinkPattern, Name, NodePattern, PathPattern,
    Quantifier, Query,
};


/// The most links one repeated link pattern may walk: `{1,1100}` at most.
pub const MAX_HOPS: u64 = 1_100;


/// Checks `query` against `graph`'s node types, link types and properties.
pub fn typecheck(graph: &Graph, query: &Query) -> Result<CheckedQuery, TypeError> {
    let mut scope = Scope::default();
    let mut paths = Vec::new();
    let mut link_at = Vec::new();
    let mut conditions = Vec::new();

    // 1. Patterns.
    for m in &query.matches {
        for pattern in &m.patterns {
            let (path, at) = declare_path(graph, &mut scope, pattern, &mut conditions)?;

            paths.push(path);
            link_at.push(at);
        }

        if let Some(filter) = &m.filter {
            conditions.push(Condition::Where(filter));
        }
    }

    // 2. Narrowing.
    narrow(graph, &mut scope.variables, &mut paths, &link_at)?;

    let cx = Cx {
        graph,
        scope: &scope,
    };

    // 3. Conditions.
    let filters = conditions
        .iter()
        .map(|c| condition(&cx, c))
        .collect::<Result<Vec<_>, _>>()?;

    // 4. RETURN and ORDER BY.
    let returns = returns(&cx, &query.returns)?;
    let order = order(&cx, &query.returns, &returns)?;

    Ok(CheckedQuery {
        variables: scope.variables,
        paths,
        filters,
        returns,
        distinct: query.returns.distinct,
        order,
        offset: query.returns.offset,
        limit: query.returns.limit,
    })
}


/// A condition found while declaring the patterns, typed once every variable is known.
enum Condition<'q> {
    /// A `WHERE`: after a `MATCH`, or inside a node or link pattern.
    Where(&'q Expr),
    /// `{name: value}` in the node pattern of `variable`: `variable.name = value`.
    Equal {
        variable: VariableId,
        written: &'q Name,
        name: &'q Name,
        value: &'q Expr,
    },
}


fn condition(cx: &Cx, c: &Condition) -> Result<TypedExpr, TypeError> {
    match c {
        Condition::Where(e) => expr::boolean(
            expr::typed(cx, e, Place::Filter)?,
            "WHERE takes a boolean",
            expr::span(e),
        ),

        Condition::Equal {
            variable,
            written,
            name,
            value,
        } => {
            let property = expr::property(cx, *variable, written, name)?;
            let value = expr::typed(cx, value, Place::Filter)?;

            expr::compare(
                property,
                Comparison::Equal,
                value,
                Some(name.start..name.end),
            )
        }
    }
}


// ---------------------------------------------------------------- 1. patterns


/// A link pattern seen, waiting for the node after it.
struct OpenHop {
    link: Option<VariableId>,
    link_types: Vec<LinkTypeId>,
    direction: Direction,
    min: u32,
    max: u32,
    at: Range<usize>,
}


/// Declares a path pattern's variables. Returns the path and where each of its link patterns is written.
fn declare_path<'q>(
    graph: &Graph,
    scope: &mut Scope,
    pattern: &'q PathPattern,
    conditions: &mut Vec<Condition<'q>>,
) -> Result<(CheckedPath, Vec<Range<usize>>), TypeError> {
    if let Some(name) = &pattern.variable {
        return Err(TypeError::new(
            Code::NotSupported,
            "path variables (`p = …`) aren't supported yet",
            Some(name.start..name.end),
        ));
    }

    let mut start = None;
    let mut hops = Vec::new();
    let mut link_at = Vec::new();
    let mut open: Option<OpenHop> = None;

    for element in &pattern.path.elements {
        match element {
            Element::Node(node) => {
                let v = declare_node(graph, scope, node, conditions)?;

                match (start, open.take()) {
                    (None, _) => start = Some(v),
                    (Some(_), Some(hop)) => {
                        link_at.push(hop.at);
                        hops.push(Hop {
                            link: hop.link,
                            link_types: hop.link_types,
                            direction: hop.direction,
                            min: hop.min,
                            max: hop.max,
                            to: v,
                        });
                    }
                    (Some(_), None) => {
                        return Err(TypeError::new(
                            Code::NotSupported,
                            "two node patterns in a row need a link pattern between them",
                            Some(node.start..node.end),
                        ));
                    }
                }
            }

            Element::Link(link) => {
                if start.is_none() || open.is_some() {
                    return Err(TypeError::new(
                        Code::NotSupported,
                        "a link pattern goes between two node patterns",
                        Some(link.start..link.end),
                    ));
                }

                open = Some(declare_link(graph, scope, link, conditions)?);
            }

            Element::Group(group) => {
                return Err(TypeError::new(
                    Code::NotSupported,
                    "repeated groups aren't supported yet; repeat one link pattern instead, like -[:FOLLOWS]->{1,3}",
                    Some(group.start..group.end),
                ));
            }
        }
    }

    if let Some(hop) = open {
        return Err(TypeError::new(
            Code::NotSupported,
            "a path ends with a node pattern",
            Some(hop.at),
        ));
    }

    let path = CheckedPath {
        search: pattern.search,
        start: start
            .expect("the parser gives a path at least one element, and a link can't come first"),
        hops,
    };

    Ok((path, link_at))
}


fn declare_node<'q>(
    graph: &Graph,
    scope: &mut Scope,
    node: &'q NodePattern,
    conditions: &mut Vec<Condition<'q>>,
) -> Result<VariableId, TypeError> {
    let all: Vec<NodeTypeId> = graph.node_types.ids().collect();
    let types = match &node.labels {
        None => all,
        Some(labels) => resolve(labels, &all, &|name| {
            graph.node_type_id(&name.text).ok_or_else(|| {
                TypeError::new(
                    Code::UnknownNodeType,
                    format!("there's no node type `{}`", name.text),
                    Some(name.start..name.end),
                )
            })
        })?,
    };

    let v = scope.node(node.variable.as_ref(), types, node.start..node.end)?;

    // `{status: 'active'}` on an unnamed node still needs a name for its errors: the property's own.
    for (name, value) in &node.properties {
        conditions.push(Condition::Equal {
            variable: v,
            written: node.variable.as_ref().unwrap_or(name),
            name,
            value,
        });
    }

    if let Some(filter) = &node.filter {
        conditions.push(Condition::Where(filter));
    }

    Ok(v)
}


fn declare_link<'q>(
    graph: &Graph,
    scope: &mut Scope,
    link: &'q LinkPattern,
    conditions: &mut Vec<Condition<'q>>,
) -> Result<OpenHop, TypeError> {
    let at = link.start..link.end;

    if let Some((name, _)) = link.properties.first() {
        return Err(TypeError::new(
            Code::LinkProperty,
            "links have no properties, so a link pattern can't match on them",
            Some(name.start..name.end),
        ));
    }

    let all: Vec<LinkTypeId> = graph.link_types.ids().collect();
    let link_types = match &link.labels {
        None => all,
        Some(labels) => resolve(labels, &all, &|name| {
            graph.link_type_id(&name.text).ok_or_else(|| {
                TypeError::new(
                    Code::UnknownLinkType,
                    format!("there's no link type `{}`", name.text),
                    Some(name.start..name.end),
                )
            })
        })?,
    };

    let (min, max) = bounds(link.quantifier, at.clone())?;

    let variable = match &link.variable {
        Some(name) if (min, max) != (1, 1) => {
            return Err(TypeError::new(
                Code::NotSupported,
                format!(
                    "`{}` names a repeated link pattern, which matches several links; name only single links",
                    name.text
                ),
                Some(name.start..name.end),
            ));
        }
        Some(name) => Some(scope.link(name, link_types.clone())?),
        None => None,
    };

    if let Some(filter) = &link.filter {
        conditions.push(Condition::Where(filter));
    }

    let direction = match link.direction {
        ast::Direction::Right => Direction::Forward,
        ast::Direction::Left => Direction::Backward,
        ast::Direction::Either => Direction::Both,
    };

    Ok(OpenHop {
        link: variable,
        link_types,
        direction,
        min,
        max,
        at,
    })
}


/// A link pattern's repeat as (min, max): (1, 1) without one. (The parser already refuses min above max.)
fn bounds(quantifier: Option<Quantifier>, at: Range<usize>) -> Result<(u32, u32), TypeError> {
    let Some(Quantifier { min, max }) = quantifier else {
        return Ok((1, 1));
    };

    let bad = |message: String| Err(TypeError::new(Code::BadRepeat, message, Some(at.clone())));

    let Some(max) = max else {
        return bad(format!(
            "a repeat needs an upper bound, like {{{min},5}} (at most {MAX_HOPS})"
        ));
    };

    if max > MAX_HOPS {
        return bad(format!(
            "a repeat walks at most {MAX_HOPS} links, not {max}"
        ));
    }

    if max == 0 {
        return bad("{0} walks no links; leave the link pattern out".to_string());
    }

    Ok((min as u32, max as u32))
}


/// The types a label expression allows, out of `all`: `:A` one, `:A|B` either, `:A&B` both (so none, for two
/// different types), `:!A` all but A, `:%` all.
fn resolve<T: Copy + Ord>(
    labels: &LabelExpr,
    all: &[T],
    find: &impl Fn(&Name) -> Result<T, TypeError>,
) -> Result<Vec<T>, TypeError> {
    let mut types = match labels {
        LabelExpr::Label(name) => vec![find(name)?],
        LabelExpr::Any => all.to_vec(),

        LabelExpr::Or(alternatives) => {
            let mut types = Vec::new();

            for alternative in alternatives {
                types.extend(resolve(alternative, all, find)?);
            }

            types
        }

        LabelExpr::And(parts) => {
            let mut types = all.to_vec();

            for part in parts {
                let allowed = resolve(part, all, find)?;

                types.retain(|t| allowed.contains(t));
            }

            types
        }

        LabelExpr::Not(inner) => {
            let excluded = resolve(inner, all, find)?;

            all.iter()
                .copied()
                .filter(|t| !excluded.contains(t))
                .collect()
        }
    };

    types.sort();
    types.dedup();

    Ok(types)
}


// ---------------------------------------------------------------- 4. RETURN and ORDER BY


fn returns(cx: &Cx, returns: &ast::Return) -> Result<Vec<CheckedReturn>, TypeError> {
    let mut checked: Vec<CheckedReturn> = Vec::with_capacity(returns.items.len());

    for (i, item) in returns.items.iter().enumerate() {
        let expr = expr::typed(cx, &item.expr, Place::Return)?;
        let column = match &item.alias {
            Some(alias) => alias.text.clone(),
            None => written(&item.expr).unwrap_or_else(|| format!("column {}", i + 1)),
        };

        if checked.iter().any(|c| c.column == column) {
            let at = match &item.alias {
                Some(alias) => Some(alias.start..alias.end),
                None => expr::span(&item.expr),
            };

            return Err(TypeError::new(
                Code::DuplicateColumn,
                format!("two columns are named `{column}`; give one an alias with AS"),
                at,
            ));
        }

        checked.push(CheckedReturn { expr, column });
    }

    Ok(checked)
}


fn order(
    cx: &Cx,
    returns: &ast::Return,
    columns: &[CheckedReturn],
) -> Result<Vec<CheckedOrder>, TypeError> {
    returns
        .order
        .iter()
        .map(|item| {
            // A name that's a RETURN alias sorts on that column.
            let alias = match &item.expr {
                Expr::Variable(name) => returns
                    .items
                    .iter()
                    .position(|r| r.alias.as_ref().is_some_and(|a| a.text == name.text)),
                _ => None,
            };

            let key = match alias {
                Some(column) => OrderKey::Column(column),
                None => OrderKey::Expr(expr::typed(cx, &item.expr, Place::Return)?),
            };

            debug_assert!(alias.is_none_or(|c| c < columns.len()));

            Ok(CheckedOrder {
                key,
                descending: item.descending,
            })
        })
        .collect()
}


/// A column's name from how its expression is written: `a`, `a.age`, `count(*)`, `count(DISTINCT a)`.
fn written(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Variable(name) => Some(name.text.clone()),
        Expr::Property(base, name) => Some(format!("{}.{}", written(base)?, name.text)),
        Expr::Call {
            name,
            distinct,
            star,
            args,
        } => {
            let inside = match (star, args.as_slice()) {
                (true, _) => "*".to_string(),
                (false, [arg]) => written(arg)?,
                _ => return None,
            };
            let distinct = if *distinct { "DISTINCT " } else { "" };

            Some(format!("{}({distinct}{inside})", name.text))
        }
        _ => None,
    }
}
