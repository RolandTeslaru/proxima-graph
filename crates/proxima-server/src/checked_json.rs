//! A checked query as JSON for people: node types, link types and variables by name instead of by number, and each
//! expression with its type.
//!
//! ```json
//! {"variables": [{"name": "a", "node_types": ["User"]}, {"name": "d", "node_types": ["Device"]}],
//!  "paths": [{"start": "a", "hops": [{"link_types": ["USES"], "direction": "Forward", "min": 1, "max": 1, "to": "d"}]}],
//!  "filters": [{"compare": "Greater", "left": {"property": "a.age", "type": "long"},
//!               "right": {"literal": {"Integer": 30}, "type": "long"}, "type": "boolean"}],
//!  "returns": [{"column": "d", "expr": {"variable": "d", "type": "node"}}], …}
//! ```

use proxima_core::graph::Graph;
use proxima_core::node::Id;
use proxima_gql::semantic_analyzer::{
    BoundVariable, CheckedExpr, CheckedQuery, OrderKey, TypedExpr, ValueType, VariableId,
};
use serde_json::{Value, json};


pub fn json(graph: &Graph, q: &CheckedQuery) -> Value {
    let name = |v: VariableId| variable_name(q, v);

    let variables: Vec<Value> = q
        .variables
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let display = v.name.clone().unwrap_or_else(|| format!("_{i}"));

            match &v.bound {
                BoundVariable::Node { types } => json!({
                    "name": display,
                    "node_types": types.iter().map(|&t| &graph.node_types[t].name).collect::<Vec<_>>(),
                }),
                BoundVariable::Link { types } => json!({
                    "name": display,
                    "link_types": types.iter().map(|&l| &graph.link_types[l].name).collect::<Vec<_>>(),
                }),
            }
        })
        .collect();

    let paths: Vec<Value> = q
        .paths
        .iter()
        .map(|path| {
            let hops: Vec<Value> = path
                .hops
                .iter()
                .map(|hop| {
                    json!({
                        "link": hop.link.map(name),
                        "link_types": hop.link_types.iter().map(|&l| &graph.link_types[l].name).collect::<Vec<_>>(),
                        "direction": format!("{:?}", hop.direction),
                        "min": hop.min,
                        "max": hop.max,
                        "to": name(hop.to),
                    })
                })
                .collect();

            json!({
                "search": path.search.map(|s| format!("{s:?}")),
                "start": name(path.start),
                "hops": hops,
            })
        })
        .collect();

    let order: Vec<Value> = q
        .order
        .iter()
        .map(|o| {
            let key = match &o.key {
                OrderKey::Column(c) => json!({"column": q.returns[*c].column}),
                OrderKey::Expr(e) => expr(q, e),
            };

            json!({"key": key, "descending": o.descending})
        })
        .collect();

    json!({
        "variables": variables,
        "paths": paths,
        "filters": q.filters.iter().map(|f| expr(q, f)).collect::<Vec<_>>(),
        "returns": q.returns.iter().map(|r| json!({"column": r.column, "expr": expr(q, &r.expr)})).collect::<Vec<_>>(),
        "distinct": q.distinct,
        "order": order,
        "offset": q.offset,
        "limit": q.limit,
        "parameters": q
            .parameters
            .iter()
            .map(|(name, p)| (name.clone(), json!(p.expected.map_or("any", |k| k.name()))))
            .collect::<serde_json::Map<_, _>>(),
    })
}


/// An expression as a small object: what it is, its parts, and `type`.
fn expr(q: &CheckedQuery, e: &TypedExpr) -> Value {
    let sub = |e: &TypedExpr| expr(q, e);

    let mut out = match &e.expr {
        CheckedExpr::Literal(literal) => json!({"literal": literal}),
        CheckedExpr::Parameter(name) => json!({"parameter": name}),
        CheckedExpr::Variable(v) => json!({"variable": variable_name(q, *v)}),
        CheckedExpr::Property { variable, name } => {
            json!({"property": format!("{}.{name}", variable_name(q, *variable))})
        }
        CheckedExpr::Compare(a, op, b) => {
            json!({"compare": format!("{op:?}"), "left": sub(a), "right": sub(b)})
        }
        CheckedExpr::And(a, b) => json!({"and": [sub(a), sub(b)]}),
        CheckedExpr::Or(a, b) => json!({"or": [sub(a), sub(b)]}),
        CheckedExpr::Not(a) => json!({"not": sub(a)}),
        CheckedExpr::IsNull { expr, negated } => {
            json!({ if *negated { "is_not_null" } else { "is_null" }: sub(expr) })
        }
        CheckedExpr::Negate(a) => json!({"negate": sub(a)}),
        CheckedExpr::Count { arg, distinct } => json!({
            "count": arg.as_deref().map_or(json!("*"), sub),
            "distinct": distinct,
        }),
    };

    out["type"] = json!(type_name(e.ty));
    out
}


fn type_name(ty: ValueType) -> &'static str {
    match ty {
        ValueType::Scalar(kind) => kind.name(),
        ValueType::Node => "node",
        ValueType::Link => "link",
        ValueType::Null => "null",
        ValueType::Parameter => "parameter",
    }
}


/// The variable's name, or `_<number>` for a node written without one.
fn variable_name(q: &CheckedQuery, v: VariableId) -> String {
    q.variables[v]
        .name
        .clone()
        .unwrap_or_else(|| format!("_{}", v.index()))
}
