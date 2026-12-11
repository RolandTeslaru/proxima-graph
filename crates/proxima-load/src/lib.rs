//! Building a graph from Quarry's Parquet datasets.
//!
//! 1. Nodes (`nodes`), one node type after another: each dataset's primary key and the properties the schema lists.
//! 2. Links (`links`), once every node exists: each link type's pairs from its backing, resolved through the keys.
//! 3. Layout: nodes renumbered in breadth-first order (`order`, `renumber`), so linked nodes sit close together.
//!
//! What was skipped (rows without a key, repeated keys, empty and dangling link keys) is counted in the `Report`.

mod links;
mod nodes;
mod parquet;
pub mod schema;
pub mod snapshot;

use std::path::{Path, PathBuf};

use arrow_schema::ArrowError;
use proxima_core::graph::Graph;
use proxima_core::order::breadth_first_order;
use proxima_core::renumber::renumber;

pub use schema::{Backing, LinkTypeSpec, NodeTypeSpec, Schema, Side};


#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },

    #[error("{path}: {source}")]
    Parquet {
        path: PathBuf,
        source: ::parquet::errors::ParquetError,
    },

    #[error("{path}: {source}")]
    Arrow { path: PathBuf, source: ArrowError },

    #[error("{path}: no column `{column}`")]
    MissingColumn { path: PathBuf, column: String },

    #[error("unknown node type `{0}`")]
    UnknownNodeType(String),
}


/// What the load kept and skipped, per node type and link type.
#[derive(Debug, Default)]
pub struct Report {
    pub node_types: Vec<NodeTypeReport>,
    pub link_types: Vec<LinkTypeReport>,
}


#[derive(Debug)]
pub struct NodeTypeReport {
    pub name: String,
    pub nodes: u64,
    /// Rows with no primary key.
    pub without_key: u64,
    /// Rows whose key an earlier row of the type already had.
    pub duplicate_keys: u64,
}


#[derive(Debug)]
pub struct LinkTypeReport {
    pub name: String,
    pub links: u64,
    /// Rows with an empty key on either side: no link.
    pub empty: u64,
    /// Rows with a key that matches no node.
    pub dangling: u64,
}


/// Loads the datasets `schema` names, from `dir`.
pub fn load(dir: &Path, schema: &Schema) -> Result<(Graph, Report), LoadError> {
    let mut report = Report::default();

    let nodes: nodes::LoadedNodes = nodes::load_nodes(dir, schema, &mut report)?;
    let link_types = links::load_links(dir, schema, &nodes, &mut report)?;

    let in_file_order = Graph {
        node_types: nodes.node_types,
        node_type_mappings: nodes.map,
        link_types,
        pk_map: nodes.keys,
    };

    let order = breadth_first_order(&in_file_order);
    let graph = renumber(in_file_order, &order);

    Ok((graph, report))
}
