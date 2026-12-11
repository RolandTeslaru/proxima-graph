//! ProximaDB's HTTP API: JSON over HTTP, for the playground and for Quarry.
//!
//! | Route | Answers |
//! |---|---|
//! | `GET /health` | how big the loaded graph is |
//! | `GET /schema` | node types with their properties and kinds, and link types with their ends |
//! | `GET /node?type=User&key=101` | one node's loaded properties |
//! | `POST /gql` `{"query": "…", "params": {…}}` | a GQL query. For now it's parsed only: a mistake comes back with its byte position, a correct query with its tokens, syntax tree, checked query and warnings (`{"parsed": {"tokens", "tree", "checked", "warnings"}}`), and a query that doesn't fit the graph, or parameters that don't fit the query, with the rule broken (`code`) and where (`at`..`end`), until the engine runs queries |
//!
//! The graph is read-only for now, shared by every request.

mod checked_json;
pub mod schema_file;
mod values;

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use proxima_collections::Id;
use proxima_core::graph::Graph;
use proxima_core::keys::Key;
use proxima_core::link::LinkType;
use proxima_gql::semantic_analyzer::{ParamValue, TypeError, Warning, check_parameters, typecheck};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};


pub type Shared = Arc<Graph>;


/// The routes, over `graph`.
pub fn router(graph: Shared) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/schema", get(schema))
        .route("/node", get(node))
        .route("/gql", post(gql))
        .with_state(graph)
}


/// A failed request: its status and a message, plus the byte position in the query when there is one.
pub struct ApiError {
    status: StatusCode,
    message: String,
    /// Where in the query the mistake is: from `at` to `end`, in bytes.
    at: Option<usize>,
    end: Option<usize>,
    /// The type checker's rule, e.g. `UnknownNodeType`.
    code: Option<String>,
}


impl ApiError {
    fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
            at: None,
            end: None,
            code: None,
        }
    }
}


impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let mut body = json!({"error": self.message});

        for (key, value) in [
            ("at", self.at.map(Value::from)),
            ("end", self.end.map(Value::from)),
            ("code", self.code.map(Value::from)),
        ] {
            if let Some(value) = value {
                body[key] = value;
            }
        }

        (self.status, Json(body)).into_response()
    }
}


// ---------------------------------------------------------------- GET /health

async fn health(State(graph): State<Shared>) -> Json<Value> {
    let links: usize = graph.link_types.iter().map(|l| l.forward.len()).sum();

    Json(json!({
        "nodes": graph.node_count(),
        "links": links,
        "node_types": graph.node_types.len(),
        "link_types": graph.link_types.len(),
    }))
}


// ---------------------------------------------------------------- GET /schema

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SchemaOut {
    node_types: Vec<NodeTypeOut>,
    /// Link types a query can name; an object-backed one appears as its `.a` and `.b` halves.
    link_types: Vec<LinkTypeOut>,
    /// Object-backed link types as a whole, e.g. BOUGHT from User to Product through Purchase.
    through_links: Vec<ThroughLinkOut>,
}


#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct NodeTypeOut {
    name: String,
    primary_key: String,
    properties: BTreeMap<String, &'static str>,
}


#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LinkTypeOut {
    name: String,
    from_type: String,
    to_type: String,
}


#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ThroughLinkOut {
    name: String,
    from_type: String,
    to_type: String,
    through: String,
}


async fn schema(State(graph): State<Shared>) -> Json<SchemaOut> {
    let type_name = |t: proxima_core::node::NodeTypeId| graph.node_types[t].name.clone();

    let node_types = graph
        .node_types
        .iter()
        .map(|t| NodeTypeOut {
            name: t.name.clone(),
            primary_key: t.primary_key_column.clone(),
            properties: t
                .properties
                .iter()
                .map(|p| (p.name.clone(), p.kind.name()))
                .collect(),
        })
        .collect();

    let link_types = graph
        .link_types
        .iter()
        .map(|l| LinkTypeOut {
            name: l.name.clone(),
            from_type: type_name(l.from_type),
            to_type: type_name(l.to_type),
        })
        .collect();

    // An intermediary object type loads as `NAME.a` (from → object) and `NAME.b` (object → to).
    let halves = |name: &str| graph.link_types.iter().find(|l| l.name == name);
    let through_links = graph
        .link_types
        .iter()
        .filter_map(|a: &LinkType| {
            let base = a.name.strip_suffix(".a")?;
            let b = halves(&format!("{base}.b"))?;

            Some(ThroughLinkOut {
                name: base.to_string(),
                from_type: type_name(a.from_type),
                to_type: type_name(b.to_type),
                through: type_name(a.to_type),
            })
        })
        .collect();

    Json(SchemaOut {
        node_types,
        link_types,
        through_links,
    })
}


// ---------------------------------------------------------------- GET /node

#[derive(Deserialize)]
struct NodeQuery {
    #[serde(rename = "type")]
    node_type: String,
    key: String,
}


async fn node(
    State(graph): State<Shared>,
    Query(q): Query<NodeQuery>,
) -> Result<Json<Value>, ApiError> {
    let not_found = |what: String| ApiError::new(StatusCode::NOT_FOUND, what);

    let t = graph
        .node_type_id(&q.node_type)
        .ok_or_else(|| not_found(format!("no node type `{}`", q.node_type)))?;

    // The key's text read as the key column's type: integer keys from digits, text keys as written.
    let integer_keys = graph.node_types[t].key.values.data_type() == &arrow_schema::DataType::Int64;

    let key = if integer_keys {
        let n = q
            .key
            .parse()
            .map_err(|_| not_found(format!("no {} `{}`", q.node_type, q.key)))?;

        Key::Int(n)
    } else {
        Key::Text(&q.key)
    };

    let g = graph
        .find(t, key)
        .ok_or_else(|| not_found(format!("no {} `{}`", q.node_type, q.key)))?;
    let (_, local) = graph.node_type_mappings.get(g);

    let properties: serde_json::Map<String, Value> = graph.node_types[t]
        .properties
        .iter()
        .map(|p| (p.name.clone(), values::json(&p.values, local.index())))
        .collect();

    Ok(Json(json!({
        "type": q.node_type,
        "key": q.key,
        "properties": properties,
    })))
}


// ---------------------------------------------------------------- POST /gql

#[derive(Deserialize)]
struct GqlRequest {
    query: String,
    #[serde(default)]
    params: BTreeMap<String, Value>,
}


async fn gql(
    State(graph): State<Shared>,
    Json(request): Json<GqlRequest>,
) -> Result<Json<Value>, ApiError> {
    let text = &request.query;
    let mistake = |e: proxima_gql::lexical_parser::ParseError| ApiError {
        status: StatusCode::BAD_REQUEST,
        message: e.message,
        at: Some(e.at),
        end: None,
        code: None,
    };

    let tokens = proxima_gql::lexical_parser::lexer::tokens(text).map_err(mistake)?;
    let query = proxima_gql::lexical_parser::parse(text).map_err(mistake)?;

    let checked = typecheck(&graph, &query).map_err(type_error)?;
    let values = param_values(&request.params)?;
    let mut warnings = checked.warnings.clone();

    warnings.extend(check_parameters(&checked, &values).map_err(type_error)?);

    // Until the engine runs queries, a valid query answers with what the front end made of it.
    let tokens: Vec<Value> = tokens
        .iter()
        .map(|t| {
            json!({
                "token": format!("{:?}", t.token),
                "text": &text[t.start..t.end],
                "start": t.start,
                "end": t.end,
            })
        })
        .collect();

    Ok(Json(json!({
        "parsed": {
            "tokens": tokens,
            "tree": query,
            "checked": checked_json::json(&graph, &checked),
            "warnings": warnings.iter().map(warning_json).collect::<Vec<_>>(),
        }
    })))
}


fn type_error(e: TypeError) -> ApiError {
    ApiError {
        status: StatusCode::BAD_REQUEST,
        message: e.message,
        at: e.at.as_ref().map(|r| r.start),
        end: e.at.as_ref().map(|r| r.end),
        code: Some(format!("{:?}", e.code)),
    }
}


fn warning_json(w: &Warning) -> Value {
    json!({
        "code": format!("{:?}", w.code),
        "message": w.message,
        "at": w.at.as_ref().map(|r| r.start),
        "end": w.at.as_ref().map(|r| r.end),
    })
}


/// The request's parameters as values the type checker knows: plain JSON values only, no lists or objects.
fn param_values(
    params: &BTreeMap<String, Value>,
) -> Result<BTreeMap<String, ParamValue>, ApiError> {
    params
        .iter()
        .map(|(name, value)| {
            let value = match value {
                Value::Null => ParamValue::Null,
                Value::Bool(b) => ParamValue::Boolean(*b),
                Value::Number(n) => match n.as_i64() {
                    Some(i) => ParamValue::Integer(i),
                    None => ParamValue::Float(n.as_f64().unwrap_or(f64::NAN)),
                },
                Value::String(text) => ParamValue::Text(text.clone()),
                Value::Array(_) | Value::Object(_) => {
                    return Err(ApiError::new(
                        StatusCode::BAD_REQUEST,
                        format!("`${name}` is a list or an object; parameters are single values"),
                    ));
                }
            };

            Ok((name.clone(), value))
        })
        .collect()
}
