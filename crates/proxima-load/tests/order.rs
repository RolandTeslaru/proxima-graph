//! The breadth-first order (`proxima_core::order`), on graphs loaded from small Parquet files.

use std::fs::File;
use std::path::Path;
use std::sync::Arc;

use arrow_array::{ArrayRef, Int64Array, RecordBatch, StringArray};
use parquet::arrow::ArrowWriter;
use proxima_collections::Id;
use proxima_core::node::NodeGlobalId;
use proxima_core::order::breadth_first_order;
use proxima_load::{Backing, LinkTypeSpec, NodeTypeSpec, Schema, load};


fn write(dir: &Path, file: &str, columns: Vec<(&str, ArrayRef)>) {
    let batch = RecordBatch::try_from_iter(columns).unwrap();
    let mut writer =
        ArrowWriter::try_new(File::create(dir.join(file)).unwrap(), batch.schema(), None).unwrap();

    writer.write(&batch).unwrap();
    writer.close().unwrap();
}


fn ints(values: &[i64]) -> ArrayRef {
    Arc::new(Int64Array::from(values.to_vec()))
}


fn texts(values: &[&str]) -> ArrayRef {
    Arc::new(StringArray::from(values.to_vec()))
}


/// Users 0, 1, 2 (global 0–2) and devices d0, d1 (global 3–4). Users 0 and 1 follow each other, 0 and 2 too; users
/// 0 and 2 use d0, user 1 uses d1. User 0 has the most links (5), so the search starts there, and the devices are
/// reached only through USES, which starts at User.
fn graph() -> proxima_core::graph::Graph {
    let dir = tempfile::tempdir().unwrap();

    write(dir.path(), "users.parquet", vec![("id", ints(&[0, 1, 2]))]);
    write(
        dir.path(),
        "devices.parquet",
        vec![("id", texts(&["d0", "d1"]))],
    );
    write(
        dir.path(),
        "follows.parquet",
        vec![("src", ints(&[0, 0, 2, 1])), ("dst", ints(&[1, 2, 0, 0]))],
    );
    write(
        dir.path(),
        "uses.parquet",
        vec![
            ("user", ints(&[0, 2, 1])),
            ("device", texts(&["d0", "d0", "d1"])),
        ],
    );

    let node = |name: &str, file: &str| NodeTypeSpec {
        name: name.to_string(),
        file: file.to_string(),
        primary_key: "id".to_string(),
        properties: vec![],
    };

    let link = |name: &str, from: &str, to: &str, file: &str, a: &str, b: &str| LinkTypeSpec {
        name: name.to_string(),
        from_type: from.to_string(),
        to_type: to.to_string(),
        backing: Backing::Dataset {
            file: file.to_string(),
            from_column: a.to_string(),
            to_column: b.to_string(),
        },
    };

    let schema = Schema {
        node_types: vec![
            node("User", "users.parquet"),
            node("Device", "devices.parquet"),
        ],
        link_types: vec![
            link("FOLLOWS", "User", "User", "follows.parquet", "src", "dst"),
            link("USES", "User", "Device", "uses.parquet", "user", "device"),
        ],
    };

    load(dir.path(), &schema).unwrap().0
}


fn numbers(order: &[NodeGlobalId]) -> Vec<usize> {
    order.iter().map(|g| g.index()).collect()
}


#[test]
fn every_node_appears_exactly_once() {
    let mut order = numbers(&breadth_first_order(&graph()));

    order.sort_unstable();

    assert_eq!(order, vec![0, 1, 2, 3, 4]);
}


#[test]
fn the_search_starts_at_the_most_linked_node_and_crosses_node_types() {
    // From user 0: the users it follows (1, 2), then its device d0 (3); then from user 1, its device d1 (4).
    assert_eq!(numbers(&breadth_first_order(&graph())), vec![0, 1, 2, 3, 4]);
}
