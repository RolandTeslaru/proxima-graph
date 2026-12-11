//! Loads ProximaDB's benchmark graph and prints what was loaded, how long it took and the memory it holds.
//!
//!     cargo run --release -p proxima-load --example social -- ~/Desktop/ProximaDB/research/data/L

use std::path::PathBuf;
use std::time::Instant;

use proxima_core::property::PropertyKind;
use proxima_load::{Backing, LinkTypeSpec, NodeTypeSpec, Schema, load};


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


fn main() {
    let dir = PathBuf::from(std::env::args().nth(1).expect("a dataset directory"));

    let started = Instant::now();
    let (graph, report) = load(&dir, &schema()).expect("load");
    let seconds = started.elapsed().as_secs_f64();

    println!("{} nodes in {seconds:.2} s\n", graph.node_count());

    for t in &report.node_types {
        println!(
            "{}: {} nodes, {} without a key, {} repeated keys",
            t.name, t.nodes, t.without_key, t.duplicate_keys
        );
    }

    for l in &report.link_types {
        println!(
            "{}: {} links, {} empty, {} dangling",
            l.name, l.links, l.empty, l.dangling
        );
    }

    let mb = |bytes: usize| bytes as f64 / 1e6;
    let links: usize = graph.link_types.iter().map(|l| l.bytes()).sum();
    let keys: usize = graph.node_types.iter().map(|t| t.key.bytes()).sum();
    let properties: usize = graph
        .node_types
        .iter()
        .flat_map(|t| &t.properties)
        .map(|p| p.bytes())
        .sum();

    println!("\n| Part | MB |\n|---|---|");
    println!("| link tables | {:.1} |", mb(links));
    println!("| key columns | {:.1} |", mb(keys));
    println!("| primary key map | {:.1} |", mb(graph.pk_map.bytes()));
    println!(
        "| node type map | {:.1} |",
        mb(graph.node_type_mappings.bytes())
    );
    println!(
        "| properties (status, language, spent) | {:.1} |",
        mb(properties)
    );
}
