//! Snapshot timings on ProximaDB's benchmark graph.
//!
//!     cargo run --release -p proxima-load --example snapshot -- write ~/Desktop/ProximaDB/research/data/L target/L.proxima
//!     cargo run --release -p proxima-load --example snapshot -- read target/L.proxima
//!
//! `write` loads the Parquet files and writes a snapshot; `read` reads one back. Run them as separate processes, so
//! each one's peak memory is its own.

use std::path::{Path, PathBuf};
use std::time::Instant;

use proxima_core::property::PropertyKind;
use proxima_load::{Backing, LinkTypeSpec, NodeTypeSpec, Schema, load, snapshot};


fn schema() -> Schema {
    let node = |name: &str, properties: &[(&str, PropertyKind)]| NodeTypeSpec {
        name: name.to_string(),
        file: format!("nodes_{name}.parquet"),
        primary_key: "nodeId".to_string(),
        properties: properties
            .iter()
            .map(|(n, k)| (n.to_string(), *k))
            .collect(),
    };

    let link = |name: &str, from: &str, to: &str| LinkTypeSpec {
        name: name.to_string(),
        from_type: from.to_string(),
        to_type: to.to_string(),
        backing: Backing::Dataset {
            file: format!("edges_{name}__{from}__{to}.parquet"),
            from_column: "src".to_string(),
            to_column: "dst".to_string(),
        },
    };

    Schema {
        node_types: vec![
            node(
                "User",
                &[
                    ("status", PropertyKind::String),
                    ("language", PropertyKind::String),
                    ("spent", PropertyKind::Double),
                ],
            ),
            node("Device", &[]),
            node("Location", &[]),
        ],
        link_types: vec![
            link("FOLLOWS", "User", "User"),
            link("USES", "User", "Device"),
            link("SEEN_AT", "Device", "Location"),
            link("LIVES_IN", "User", "Location"),
        ],
    }
}


fn size(dir: &Path) -> u64 {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().metadata().unwrap().len())
        .sum()
}


fn main() {
    let args: Vec<String> = std::env::args().collect();

    match args[1].as_str() {
        "write" => {
            let (data, out) = (PathBuf::from(&args[2]), PathBuf::from(&args[3]));

            let started = Instant::now();
            let (graph, _) = load(&data, &schema()).expect("load");
            println!(
                "load from Parquet: {:.2} s",
                started.elapsed().as_secs_f64()
            );

            let started = Instant::now();
            snapshot::write(&graph, &out).expect("write");
            println!(
                "write snapshot: {:.2} s, {:.0} MB",
                started.elapsed().as_secs_f64(),
                size(&out) as f64 / 1e6
            );
        }

        "read" => {
            let at = PathBuf::from(&args[2]);

            let started = Instant::now();
            let graph = snapshot::read(&at).expect("read");
            println!(
                "read snapshot: {:.2} s, {} nodes, {} link types",
                started.elapsed().as_secs_f64(),
                graph.node_count(),
                graph.link_types.len()
            );
        }

        other => panic!("unknown mode {other}"),
    }
}
