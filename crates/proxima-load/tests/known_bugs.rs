//! ProximaDB's known loading bugs (its `tests/known_bugs.rs`), checked against this loader.

use std::fs::File;
use std::path::Path;
use std::sync::Arc;

use arrow_array::cast::AsArray;
use arrow_array::types::{Date32Type, Int32Type, TimestampMicrosecondType};
use arrow_array::{Array, ArrayRef, Int64Array, RecordBatch, StringArray};
use parquet::arrow::ArrowWriter;
use proxima_core::property::PropertyKind;
use proxima_load::{NodeTypeSpec, Schema, load};


fn write(dir: &Path, columns: Vec<(&str, ArrayRef)>) {
    let batch = RecordBatch::try_from_iter(columns).unwrap();
    let file = File::create(dir.join("people.parquet")).unwrap();
    let mut writer = ArrowWriter::try_new(file, batch.schema(), None).unwrap();

    writer.write(&batch).unwrap();
    writer.close().unwrap();
}


/// Loads one Person type with `key` and the one property `name` of `kind`, and returns that property's values.
fn loaded(name: &str, kind: PropertyKind, values: ArrayRef) -> ArrayRef {
    let dir = tempfile::tempdir().unwrap();
    let keys: Vec<String> = (0..values.len()).map(|i| format!("p{i}")).collect();

    write(
        dir.path(),
        vec![("key", Arc::new(StringArray::from(keys))), (name, values)],
    );

    let schema = Schema {
        node_types: vec![NodeTypeSpec {
            name: "Person".to_string(),
            file: "people.parquet".to_string(),
            primary_key: "key".to_string(),
            properties: vec![(name.to_string(), kind)],
        }],
        link_types: vec![],
    };
    let (graph, _) = load(dir.path(), &schema).unwrap();

    graph.node_types[proxima_collections::Id::new(0)].properties[0]
        .values
        .clone()
}


#[test]
fn parquet_empty_string_is_a_value() {
    let notes = loaded(
        "note",
        PropertyKind::String,
        Arc::new(StringArray::from(vec![Some(""), None])),
    );

    assert!(notes.is_valid(0), "an empty string is a value");
    assert!(!notes.is_valid(1), "a null is no value");
}


#[test]
fn parquet_columns_with_dots() {
    let cities = loaded(
        "address.city",
        PropertyKind::String,
        Arc::new(StringArray::from(vec!["Cluj"])),
    );

    assert_eq!(cities.as_string::<i32>().value(0), "Cluj");
}


#[test]
fn a_loaded_integer_doesnt_wrap() {
    let n = loaded(
        "n",
        PropertyKind::Integer,
        Arc::new(Int64Array::from(vec![3_000_000_000])),
    );

    // Wrapping round would give -1,294,967,296. A value that doesn't fit an Integer becomes no value instead.
    assert!(n.is_null(0) || n.as_primitive::<Int32Type>().value(0) > 0);
}


#[test]
fn impossible_dates_are_refused() {
    let texts = vec![
        "2025-02-30",
        "2025-13-01",
        "2025-00-10",
        "2025-04-31",
        "2025-01-01junk",
        "2025-03-05",
    ];
    let dates = loaded("d", PropertyKind::Date, Arc::new(StringArray::from(texts)));

    for row in 0..5 {
        assert!(dates.is_null(row), "row {row} should be refused");
    }

    assert_eq!(dates.as_primitive::<Date32Type>().value(5), 20_152);
}


#[test]
fn timestamp_offsets_are_applied() {
    let texts = vec!["2026-01-01T08:00:00Z", "2026-01-01T10:00:00+02:00"];
    let at = loaded(
        "at",
        PropertyKind::Timestamp,
        Arc::new(StringArray::from(texts)),
    );
    let micros = at.as_primitive::<TimestampMicrosecondType>();

    assert_eq!(micros.value(0), micros.value(1));
}
