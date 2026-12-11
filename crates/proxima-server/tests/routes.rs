//! The HTTP routes, called in process on a small graph loaded from Parquet.

use std::fs::File;
use std::path::Path;
use std::sync::Arc;

use arrow_array::{ArrayRef, Float64Array, Int64Array, RecordBatch, StringArray};
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use parquet::arrow::ArrowWriter;
use proxima_server::{router, schema_file};
use serde_json::{Value, json};
use tower::ServiceExt;


fn write(dir: &Path, file: &str, columns: Vec<(&str, ArrayRef)>) {
    let batch = RecordBatch::try_from_iter(columns).unwrap();
    let mut writer =
        ArrowWriter::try_new(File::create(dir.join(file)).unwrap(), batch.schema(), None).unwrap();

    writer.write(&batch).unwrap();
    writer.close().unwrap();
}


/// Users 101, 205, 333 with a status and a spend, devices d1, d2, follows, a device foreign key, and an
/// intermediary Ownership type, described by a schema file as the server reads it.
fn app() -> axum::Router {
    let dir = tempfile::tempdir().unwrap();
    let at = dir.path();

    write(
        at,
        "users.parquet",
        vec![
            ("nodeId", Arc::new(Int64Array::from(vec![101, 205, 333]))),
            (
                "status",
                Arc::new(StringArray::from(vec!["active", "banned", "active"])),
            ),
            (
                "spent",
                Arc::new(Float64Array::from(vec![12.5, 300.0, 0.0])),
            ),
            (
                "device_id",
                Arc::new(StringArray::from(vec!["d1", "d2", "d1"])),
            ),
        ],
    );
    write(
        at,
        "devices.parquet",
        vec![("nodeId", Arc::new(StringArray::from(vec!["d1", "d2"])))],
    );
    write(
        at,
        "follows.parquet",
        vec![
            ("src", Arc::new(Int64Array::from(vec![101, 205]))),
            ("dst", Arc::new(Int64Array::from(vec![205, 333]))),
        ],
    );
    write(
        at,
        "ownerships.parquet",
        vec![
            ("id", Arc::new(StringArray::from(vec!["o1"]))),
            ("user_id", Arc::new(Int64Array::from(vec![101]))),
            ("device_id", Arc::new(StringArray::from(vec!["d2"]))),
        ],
    );

    let schema = json!({
        "node_types": [
            {"name": "User", "file": "users.parquet", "primary_key": "nodeId",
             "properties": {"status": "string", "spent": "double"}},
            {"name": "Device", "file": "devices.parquet", "primary_key": "nodeId"},
            {"name": "Ownership", "file": "ownerships.parquet", "primary_key": "id"}
        ],
        "link_types": [
            {"name": "FOLLOWS", "from_type": "User", "to_type": "User",
             "backing": {"dataset": {"file": "follows.parquet", "a": "src", "b": "dst"}}},
            {"name": "USES", "from_type": "User", "to_type": "Device",
             "backing": {"foreign_key": {"side": "a", "property": "device_id"}}},
            {"name": "OWNS", "from_type": "User", "to_type": "Device",
             "backing": {"object": {"type": "Ownership", "a": "user_id", "b": "device_id"}}}
        ]
    });

    std::fs::write(at.join("schema.json"), schema.to_string()).unwrap();

    let schema = schema_file::read(&at.join("schema.json")).unwrap();
    let (graph, _) = proxima_load::load(at, &schema).unwrap();

    router(Arc::new(graph))
}


async fn call(request: Request<Body>) -> (StatusCode, Value) {
    let response = app().oneshot(request).await.unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();

    (status, serde_json::from_slice(&body).unwrap())
}


async fn get(uri: &str) -> (StatusCode, Value) {
    call(Request::get(uri).body(Body::empty()).unwrap()).await
}


async fn gql(query: &str) -> (StatusCode, Value) {
    let body = json!({"query": query}).to_string();
    let request = Request::post("/gql")
        .header("content-type", "application/json")
        .body(Body::from(body))
        .unwrap();

    call(request).await
}


#[tokio::test]
async fn health_counts_the_graph() {
    let (status, body) = get("/health").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["nodes"], 3 + 2 + 1);
    assert_eq!(body["link_types"], 4);
}


#[tokio::test]
async fn the_schema_lists_types_properties_and_object_backed_links() {
    let (_, body) = get("/schema").await;

    assert_eq!(body["nodeTypes"][0]["name"], "User");
    assert_eq!(body["nodeTypes"][0]["properties"]["spent"], "double");
    assert!(
        body["linkTypes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["name"] == "OWNS.a")
    );
    assert_eq!(
        body["throughLinks"][0],
        json!({"name": "OWNS", "fromType": "User", "toType": "Device", "through": "Ownership"})
    );
}


#[tokio::test]
async fn a_node_by_its_key_shows_its_properties() {
    let (status, body) = get("/node?type=User&key=205").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body["properties"],
        json!({"status": "banned", "spent": 300.0})
    );
}


#[tokio::test]
async fn an_unknown_node_is_404() {
    assert_eq!(
        get("/node?type=User&key=999").await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        get("/node?type=User&key=abc").await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(get("/node?type=Nope&key=1").await.0, StatusCode::NOT_FOUND);
}


#[tokio::test]
async fn a_gql_mistake_says_where_it_is() {
    let (status, body) = gql("MATCH (a RETURN a").await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["at"], 9);
}


#[tokio::test]
async fn valid_gql_answers_with_its_tokens_and_tree() {
    let (status, body) = gql("MATCH (a:User)-[:FOLLOWS]->(b) RETURN b").await;

    assert_eq!(status, StatusCode::OK);

    let tokens = body["parsed"]["tokens"].as_array().unwrap();

    assert_eq!(tokens[0]["token"], r#"Word("MATCH")"#);
    assert_eq!(tokens[0]["text"], "MATCH");
    assert_eq!(
        (&tokens[1]["start"], &tokens[1]["end"]),
        (&6.into(), &7.into())
    );
    assert_eq!(tokens[1]["token"], "LeftParen");
    assert!(
        tokens
            .iter()
            .any(|t| t["token"] == "RightArrow" && t["text"] == "->")
    );

    let path = &body["parsed"]["tree"]["matches"][0]["patterns"][0]["path"]["elements"];

    assert_eq!(path[0]["Node"]["labels"]["Label"]["text"], "User");
    assert_eq!(path[1]["Link"]["labels"]["Label"]["text"], "FOLLOWS");
    assert_eq!(path[1]["Link"]["direction"], "Right");
}


#[tokio::test]
async fn valid_gql_answers_with_its_checked_query() {
    let (status, body) = gql("MATCH (a:User)-[:USES]->(d) WHERE a.spent > 10 RETURN d").await;

    assert_eq!(status, StatusCode::OK);

    let checked = &body["parsed"]["checked"];

    assert_eq!(checked["variables"][1]["name"], "d");
    assert_eq!(checked["variables"][1]["node_types"], json!(["Device"]));
    assert_eq!(
        checked["paths"][0]["hops"][0]["link_types"],
        json!(["USES"])
    );
    assert_eq!(checked["filters"][0]["compare"], "Greater");
    assert_eq!(checked["filters"][0]["left"]["type"], "double");
    assert_eq!(checked["returns"][0]["column"], "d");
}


#[tokio::test]
async fn a_query_that_doesnt_fit_the_graph_says_which_rule_and_where() {
    let query = "MATCH (a:Usr) RETURN a";
    let (status, body) = gql(query).await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "UnknownNodeType");

    let (at, end) = (
        body["at"].as_u64().unwrap() as usize,
        body["end"].as_u64().unwrap() as usize,
    );

    assert_eq!(&query[at..end], "Usr");
}


async fn gql_with(query: &str, params: Value) -> (StatusCode, Value) {
    let body = json!({"query": query, "params": params}).to_string();
    let request = Request::post("/gql")
        .header("content-type", "application/json")
        .body(Body::from(body))
        .unwrap();

    call(request).await
}


#[tokio::test]
async fn parameters_are_checked_against_the_query() {
    let query = "MATCH (a:User) WHERE a.spent > $min RETURN a";

    let (status, body) = gql_with(query, json!({"min": 10})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["parsed"]["checked"]["parameters"]["min"], "double");

    let (status, body) = gql_with(query, json!({"min": "lots"})).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "WrongType");

    let (status, body) = gql_with(query, json!({})).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "MissingParameter");
}


#[tokio::test]
async fn warnings_come_back_with_the_answer() {
    let (status, body) = gql("MATCH (a:User), (d:Device) RETURN a, d LIMIT 3").await;

    assert_eq!(status, StatusCode::OK);

    let codes: Vec<&str> = body["parsed"]["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["code"].as_str().unwrap())
        .collect();

    assert_eq!(codes, ["UnlinkedPatterns", "LimitWithoutOrder"]);
}
