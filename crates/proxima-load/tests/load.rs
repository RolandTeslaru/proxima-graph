//! Loading small Parquet datasets written here, one per backing, and checking the graph and the report.

use std::fs::File;
use std::path::Path;
use std::sync::Arc;

use arrow_array::cast::AsArray;
use arrow_array::{Array, ArrayRef, Int64Array, RecordBatch, StringArray};
use parquet::arrow::ArrowWriter;
use proxima_collections::Id;
use proxima_core::graph::Graph;
use proxima_core::keys::Key;
use proxima_core::node::{NodeLocalId, NodeTypeId};
use proxima_core::property::PropertyKind;
use proxima_load::{Backing, LinkTypeSpec, NodeTypeSpec, Report, Schema, Side, load};


fn write(dir: &Path, file: &str, columns: Vec<(&str, ArrayRef)>) {
    let batch = RecordBatch::try_from_iter(columns).unwrap();
    let mut writer =
        ArrowWriter::try_new(File::create(dir.join(file)).unwrap(), batch.schema(), None).unwrap();

    writer.write(&batch).unwrap();
    writer.close().unwrap();
}


fn ints(values: Vec<Option<i64>>) -> ArrayRef {
    Arc::new(Int64Array::from(values))
}


fn texts(values: Vec<Option<&str>>) -> ArrayRef {
    Arc::new(StringArray::from(values))
}


/// Users 101, 205, 333 (one row without a key, one repeating 205); devices d1, d2; follows between users; a
/// device foreign key on users; and ownerships as an intermediary object type, with user keys written as text.
fn dataset(dir: &Path) -> Schema {
    write(
        dir,
        "users.parquet",
        vec![
            (
                "nodeId",
                ints(vec![Some(101), Some(205), Some(333), None, Some(205)]),
            ),
            (
                "status",
                texts(vec![
                    Some("active"),
                    Some("banned"),
                    Some("active"),
                    Some("active"),
                    None,
                ]),
            ),
            (
                "device_id",
                texts(vec![
                    Some("d1"),
                    Some("d1"),
                    Some("d9"),
                    Some("d2"),
                    Some("d2"),
                ]),
            ),
        ],
    );

    write(
        dir,
        "devices.parquet",
        vec![
            ("nodeId", texts(vec![Some("d1"), Some("d2")])),
            ("os", texts(vec![Some("ios"), Some("android")])),
        ],
    );

    write(
        dir,
        "follows.parquet",
        vec![
            (
                "src",
                ints(vec![Some(101), Some(101), Some(333), Some(205), None]),
            ),
            (
                "dst",
                ints(vec![Some(205), Some(333), Some(101), Some(999), Some(101)]),
            ),
        ],
    );

    write(
        dir,
        "ownerships.parquet",
        vec![
            ("id", texts(vec![Some("o1"), Some("o2")])),
            ("user_id", texts(vec![Some("101"), Some("205")])),
            ("device_id", texts(vec![Some("d2"), Some("d1")])),
        ],
    );

    let node = |name: &str, file: &str, properties: Vec<(&str, PropertyKind)>| NodeTypeSpec {
        name: name.to_string(),
        file: file.to_string(),
        primary_key: if name == "Ownership" { "id" } else { "nodeId" }.to_string(),
        properties: properties
            .into_iter()
            .map(|(n, k)| (n.to_string(), k))
            .collect(),
    };

    let link = |name: &str, from: &str, to: &str, backing| LinkTypeSpec {
        name: name.to_string(),
        from_type: from.to_string(),
        to_type: to.to_string(),
        backing,
    };

    Schema {
        node_types: vec![
            node(
                "User",
                "users.parquet",
                vec![("status", PropertyKind::String)],
            ),
            node("Device", "devices.parquet", vec![]),
            node("Ownership", "ownerships.parquet", vec![]),
        ],
        link_types: vec![
            link(
                "FOLLOWS",
                "User",
                "User",
                Backing::Dataset {
                    file: "follows.parquet".to_string(),
                    from_column: "src".to_string(),
                    to_column: "dst".to_string(),
                },
            ),
            link(
                "USES",
                "User",
                "Device",
                Backing::ForeignKey {
                    side: Side::From,
                    property: "device_id".to_string(),
                },
            ),
            link(
                "OWNS",
                "User",
                "Device",
                Backing::Object {
                    node_type: "Ownership".to_string(),
                    from_property: "user_id".to_string(),
                    to_property: "device_id".to_string(),
                },
            ),
        ],
    }
}


fn loaded() -> (Graph, Report) {
    let dir = tempfile::tempdir().unwrap();
    let schema = dataset(dir.path());

    load(dir.path(), &schema).unwrap()
}


/// The local position of the node of type `t` with `key`.
fn local(graph: &Graph, t: NodeTypeId, key: Key) -> NodeLocalId {
    let g = graph.find(t, key).expect("the key exists");

    graph.node_type_mappings.position(t, g)
}


#[test]
fn rows_without_a_key_and_repeated_keys_are_skipped() {
    let (graph, report) = loaded();
    let users = &report.node_types[0];

    assert_eq!(
        (users.nodes, users.without_key, users.duplicate_keys),
        (3, 1, 1)
    );
    assert_eq!(graph.node_count(), 3 + 2 + 2);
}


#[test]
fn keys_find_their_nodes_as_integers_and_as_text() {
    let (graph, _) = loaded();
    let user = graph.node_type_id("User").unwrap();
    let device = graph.node_type_id("Device").unwrap();

    assert_eq!(local(&graph, user, Key::Int(333)), NodeLocalId::new(2));
    assert_eq!(local(&graph, device, Key::Text("d2")), NodeLocalId::new(1));
    assert_eq!(graph.find(user, Key::Text("333")), None);
    assert_eq!(
        graph
            .find(device, Key::Text("d1"))
            .map(|g| graph.node_type_mappings.type_of(g)),
        Some(device)
    );
}


#[test]
fn a_join_dataset_links_its_pairs_and_counts_the_rest() {
    let (graph, report) = loaded();
    let user = graph.node_type_id("User").unwrap();
    let follows = &graph.link_types[graph.link_type_id("FOLLOWS").unwrap()];
    let ana = local(&graph, user, Key::Int(101));

    let followed: Vec<_> = follows.forward.neighbors(ana).to_vec();
    let followers: Vec<_> = follows.backward.neighbors(ana).to_vec();

    assert_eq!(followed, vec![NodeLocalId::new(1), NodeLocalId::new(2)]);
    assert_eq!(followers, vec![NodeLocalId::new(2)]);
    assert_eq!(
        (
            report.link_types[0].links,
            report.link_types[0].empty,
            report.link_types[0].dangling
        ),
        (3, 1, 1)
    );
}


#[test]
fn a_foreign_key_links_each_row_to_the_key_it_holds() {
    let (graph, report) = loaded();
    let user = graph.node_type_id("User").unwrap();
    let uses = &graph.link_types[graph.link_type_id("USES").unwrap()];

    // 205's second row was a repeat and isn't loaded; 333 points at d9, which doesn't exist.
    assert_eq!(
        uses.forward.neighbors(local(&graph, user, Key::Int(205))),
        &[NodeLocalId::new(0)]
    );
    assert_eq!(
        (report.link_types[1].links, report.link_types[1].dangling),
        (2, 1)
    );
}


#[test]
fn an_intermediary_object_makes_two_link_types_and_text_keys_find_integer_ones() {
    let (graph, _) = loaded();
    let user = graph.node_type_id("User").unwrap();
    let to_ownership = &graph.link_types[graph.link_type_id("OWNS.a").unwrap()];
    let to_device = &graph.link_types[graph.link_type_id("OWNS.b").unwrap()];

    let ownership = to_ownership
        .forward
        .neighbors(local(&graph, user, Key::Int(101)))[0];

    assert_eq!(
        to_device.forward.neighbors(ownership),
        &[NodeLocalId::new(1)]
    );
}


#[test]
fn properties_keep_only_the_loaded_rows() {
    let (graph, _) = loaded();
    let user = graph.node_type_id("User").unwrap();
    let status = graph.property_column(user, "status").unwrap();

    // Three users, two distinct statuses: mostly unique, so kept as text rather than coded.
    let values = status.values.as_string::<i32>();

    assert_eq!(values.len(), 3);
    assert_eq!(values.value(1), "banned");
}
