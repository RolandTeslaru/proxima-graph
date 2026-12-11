//! Step 1: nodes, one node type after another.
//!
//! For each node type, its primary key column and its property columns are read from its dataset. A row without a
//! key, or with a key an earlier row of the type already had, is skipped and counted. The kept rows become the
//! type's nodes, in file order, and each key goes into the primary key map.

use std::path::Path;

use arrow_array::{Array, ArrayRef, BooleanArray};
use arrow_schema::DataType;
use arrow_select::filter::filter;
use proxima_collections::{Id, IndexVec};
use proxima_core::keys::{PrimaryKeyMap, keys};
use proxima_core::node::{NodeType, NodeTypeId, NodeTypeMap};
use proxima_core::property::{PropertyColumn, PropertyKind};
use rustc_hash::FxHashSet;

use crate::parquet::read_columns;
use crate::schema::{NodeTypeSpec, Schema};
use crate::{LoadError, NodeTypeReport, Report};


/// The node types, the map from nodes to types, and the primary key map: everything links are resolved against.
pub(crate) struct LoadedNodes {
    pub(crate) node_types: IndexVec<NodeTypeId, NodeType>,
    pub(crate) map: NodeTypeMap,
    pub(crate) keys: PrimaryKeyMap,
    /// Per node type, which rows of its dataset became nodes: a link read from the same dataset (a foreign key, an
    /// intermediary object) uses only these rows.
    pub(crate) kept: IndexVec<NodeTypeId, BooleanArray>,
}


impl LoadedNodes {
    pub(crate) fn type_named(&self, name: &str) -> Result<NodeTypeId, LoadError> {
        self.node_types
            .position(|t| t.name == name)
            .ok_or_else(|| LoadError::UnknownNodeType(name.to_string()))
    }
}


pub(crate) fn load_nodes(
    dir: &Path,
    schema: &Schema,
    report: &mut Report,
) -> Result<LoadedNodes, LoadError> {
    let mut nodes = LoadedNodes {
        node_types: IndexVec::new(),
        map: NodeTypeMap::new(schema.node_types.len()),
        keys: PrimaryKeyMap::default(),
        kept: IndexVec::new(),
    };

    for (index, spec) in schema.node_types.iter().enumerate() {
        let t = NodeTypeId::new(index);
        let path = dir.join(&spec.file);

        let (node_type, kept, type_report) = load_node_type(&path, spec)?;
        let count = node_type.key.values.len();

        nodes.node_types.push(node_type);
        nodes.kept.push(kept);
        nodes.map.reserve(count);

        for _ in 0..count {
            let (g, local) = nodes.map.push(t);
            let key = nodes.node_types[t].key_at(local);

            nodes.keys.insert(t, key, g);
        }

        report.node_types.push(type_report);
    }

    Ok(nodes)
}


/// One node type's dataset: its key column with rows without a key and repeated keys dropped, and its properties
/// for the same rows.
fn load_node_type(
    path: &Path,
    spec: &NodeTypeSpec,
) -> Result<(NodeType, BooleanArray, NodeTypeReport), LoadError> {
    let mut columns = vec![spec.primary_key.as_str()];
    columns.extend(spec.properties.iter().map(|(name, _)| name.as_str()));

    let batch = read_columns(path, &columns)?;
    let arrow = |source| LoadError::Arrow {
        path: path.to_path_buf(),
        source,
    };

    let raw_key = batch
        .column_by_name(&spec.primary_key)
        .expect("read with the key column");
    let (key_kind, key) = key_column(raw_key).map_err(arrow)?;

    let mut report = NodeTypeReport {
        name: spec.name.clone(),
        nodes: 0,
        without_key: 0,
        duplicate_keys: 0,
    };

    let mut seen = FxHashSet::default();
    let keep: Vec<bool> = keys(&key)
        .into_iter()
        .map(|key| match key {
            None => {
                report.without_key += 1;
                false
            }
            Some(key) if !seen.insert(key) => {
                report.duplicate_keys += 1;
                false
            }
            Some(_) => true,
        })
        .collect();

    report.nodes = keep.iter().filter(|&&k| k).count() as u64;

    let keep = BooleanArray::from(keep);
    let kept = |column: &ArrayRef| -> Result<ArrayRef, LoadError> {
        if report.nodes as usize == column.len() {
            return Ok(column.clone());
        }

        filter(column, &keep).map_err(arrow)
    };

    let key = PropertyColumn::new(&spec.primary_key, key_kind, &kept(&key)?).map_err(arrow)?;

    let mut properties = Vec::with_capacity(spec.properties.len());

    for (name, kind) in &spec.properties {
        let column = batch
            .column_by_name(name)
            .expect("read with every property");
        let property = PropertyColumn::new(name, *kind, &kept(column)?).map_err(arrow)?;

        properties.push(property);
    }

    let node_type = NodeType {
        name: spec.name.clone(),
        primary_key_column: spec.primary_key.clone(),
        key,
        properties,
    };

    Ok((node_type, keep, report))
}


/// A primary key column as a key column: integers become `Int64`, anything else text.
fn key_column(raw: &ArrayRef) -> Result<(PropertyKind, ArrayRef), arrow_schema::ArrowError> {
    let (kind, data_type) = if raw.data_type().is_integer() {
        (PropertyKind::Long, DataType::Int64)
    } else {
        (PropertyKind::String, DataType::Utf8)
    };

    let column = arrow_cast::cast(raw, &data_type)?;

    Ok((kind, column))
}
