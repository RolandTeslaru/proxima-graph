//! Snapshots: what's read back equals what was written, and a damaged snapshot is refused rather than trusted.

use std::fs::{self, File, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::Arc;

use arrow_array::{Array, ArrayRef, Float64Array, Int64Array, RecordBatch, StringArray};
use parquet::arrow::ArrowWriter;
use proxima_core::graph::Graph;
use proxima_core::keys::Key;
use proxima_core::property::PropertyKind;
use proxima_load::snapshot::{self, SnapshotError};
use proxima_load::{Backing, LinkTypeSpec, NodeTypeSpec, Schema, Side, load};


fn write_parquet(dir: &Path, file: &str, columns: Vec<(&str, ArrayRef)>) {
    let batch = RecordBatch::try_from_iter(columns).unwrap();
    let mut writer =
        ArrowWriter::try_new(File::create(dir.join(file)).unwrap(), batch.schema(), None).unwrap();

    writer.write(&batch).unwrap();
    writer.close().unwrap();
}


/// Users with integer keys, a coded status and a spend; devices with text keys; follows and a device foreign key.
fn loaded(dir: &Path) -> Graph {
    let statuses: Vec<&str> = (0..40)
        .map(|i| if i % 3 == 0 { "banned" } else { "active" })
        .collect();

    write_parquet(
        dir,
        "users.parquet",
        vec![
            ("id", Arc::new(Int64Array::from_iter_values(0..40))),
            ("status", Arc::new(StringArray::from(statuses))),
            (
                "spent",
                Arc::new(Float64Array::from_iter_values(
                    (0..40).map(|i| i as f64 * 1.5),
                )),
            ),
            (
                "device",
                Arc::new(StringArray::from_iter_values(
                    (0..40).map(|i| format!("d{}", i % 7)),
                )),
            ),
        ],
    );
    write_parquet(
        dir,
        "devices.parquet",
        vec![(
            "id",
            Arc::new(StringArray::from_iter_values(
                (0..7).map(|i| format!("d{i}")),
            )),
        )],
    );
    write_parquet(
        dir,
        "follows.parquet",
        vec![
            (
                "src",
                Arc::new(Int64Array::from_iter_values((0..120).map(|i| i % 40))),
            ),
            (
                "dst",
                Arc::new(Int64Array::from_iter_values(
                    (0..120).map(|i| (i * 7 + 3) % 40),
                )),
            ),
        ],
    );

    let schema = Schema {
        node_types: vec![
            NodeTypeSpec {
                name: "User".to_string(),
                file: "users.parquet".to_string(),
                primary_key: "id".to_string(),
                properties: vec![
                    ("status".to_string(), PropertyKind::String),
                    ("spent".to_string(), PropertyKind::Double),
                ],
            },
            NodeTypeSpec {
                name: "Device".to_string(),
                file: "devices.parquet".to_string(),
                primary_key: "id".to_string(),
                properties: vec![],
            },
        ],
        link_types: vec![
            LinkTypeSpec {
                name: "FOLLOWS".to_string(),
                from_type: "User".to_string(),
                to_type: "User".to_string(),
                backing: Backing::Dataset {
                    file: "follows.parquet".to_string(),
                    from_column: "src".to_string(),
                    to_column: "dst".to_string(),
                },
            },
            LinkTypeSpec {
                name: "USES".to_string(),
                from_type: "User".to_string(),
                to_type: "Device".to_string(),
                backing: Backing::ForeignKey {
                    side: Side::From,
                    property: "device".to_string(),
                },
            },
        ],
    };

    load(dir, &schema).unwrap().0
}


fn assert_same(a: &Graph, b: &Graph) {
    assert_eq!(a.node_count(), b.node_count());
    assert_eq!(a.node_types.len(), b.node_types.len());
    assert_eq!(a.link_types.len(), b.link_types.len());

    for (x, y) in a.node_types.iter().zip(b.node_types.iter()) {
        assert_eq!(x.name, y.name);
        assert_eq!(x.key.values.to_data(), y.key.values.to_data());

        for (p, q) in x.properties.iter().zip(&y.properties) {
            assert_eq!((&p.name, p.kind), (&q.name, q.kind));
            assert_eq!(p.values.to_data(), q.values.to_data(), "{}", p.name);
        }
    }

    for (x, y) in a.link_types.iter().zip(b.link_types.iter()) {
        assert_eq!(
            (&x.name, x.from_type, x.to_type),
            (&y.name, y.from_type, y.to_type)
        );
        assert_eq!(x.forward.offsets, y.forward.offsets);
        assert_eq!(x.forward.points_to, y.forward.points_to);
        assert_eq!(x.backward.offsets, y.backward.offsets);
        assert_eq!(x.backward.points_to, y.backward.points_to);
    }
}


#[test]
fn a_snapshot_reads_back_the_same_graph() {
    let dir = tempfile::tempdir().unwrap();
    let graph = loaded(dir.path());
    let at = dir.path().join("social.proxima");

    snapshot::write(&graph, &at).unwrap();

    let read = snapshot::read(&at).unwrap();

    assert_same(&graph, &read);
}


#[test]
fn keys_find_their_nodes_after_reading() {
    let dir = tempfile::tempdir().unwrap();
    let graph = loaded(dir.path());
    let at = dir.path().join("social.proxima");

    snapshot::write(&graph, &at).unwrap();

    let read = snapshot::read(&at).unwrap();
    let user = read.node_type_id("User").unwrap();
    let device = read.node_type_id("Device").unwrap();

    assert_eq!(
        read.find(user, Key::Int(17)),
        graph.find(user, Key::Int(17))
    );
    assert_eq!(
        read.find(device, Key::Text("d3")),
        graph.find(device, Key::Text("d3"))
    );
    assert!(read.find(user, Key::Int(999)).is_none());
}


#[test]
fn writing_again_replaces_the_old_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let graph = loaded(dir.path());
    let at = dir.path().join("social.proxima");

    snapshot::write(&graph, &at).unwrap();
    snapshot::write(&graph, &at).unwrap();

    assert_same(&graph, &snapshot::read(&at).unwrap());
    assert!(!dir.path().join("social.proxima.partial").exists());
}


/// Flips one byte `from_end` bytes before the end of the link arrays (just before the manifest).
fn flip_a_byte_in_a_table(graph_file: &Path) {
    let bytes = fs::read(graph_file).unwrap();
    let manifest_at = u64::from_le_bytes(bytes[16..24].try_into().unwrap());
    let target = manifest_at - 100;

    let mut file = OpenOptions::new().write(true).open(graph_file).unwrap();

    file.seek(SeekFrom::Start(target)).unwrap();
    file.write_all(&[bytes[target as usize] ^ 0xFF]).unwrap();
}


#[test]
fn a_changed_byte_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let at = dir.path().join("social.proxima");

    snapshot::write(&loaded(dir.path()), &at).unwrap();
    flip_a_byte_in_a_table(&at.join("graph.proxima"));

    assert!(matches!(
        snapshot::read(&at),
        Err(SnapshotError::Corrupt { .. })
    ));
}


#[test]
fn a_cut_short_file_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let at = dir.path().join("social.proxima");

    snapshot::write(&loaded(dir.path()), &at).unwrap();

    let file = at.join("graph.proxima");
    let len = fs::metadata(&file).unwrap().len();

    OpenOptions::new()
        .write(true)
        .open(&file)
        .unwrap()
        .set_len(len / 2)
        .unwrap();

    assert!(snapshot::read(&at).is_err());
}


#[test]
fn something_else_is_not_a_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let at = dir.path().join("social.proxima");

    fs::create_dir(&at).unwrap();
    fs::write(at.join("graph.proxima"), b"PAR1 this is not ours").unwrap();

    assert!(matches!(
        snapshot::read(&at),
        Err(SnapshotError::NotASnapshot { .. })
    ));
}
