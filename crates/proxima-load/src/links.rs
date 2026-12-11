//! Step 2: links, once every node exists, since a key may point at a type loaded later.
//!
//! Each link type's pairs come from its backing (`Backing`): a join dataset, a foreign key column, or an intermediary
//! object type, which makes two link types. Each side's keys are looked up in the primary key map, in parallel. An
//! empty key makes no link, and a key that matches no node is a dangling link; both are counted.

use std::path::Path;

use arrow_array::{Array, ArrayRef};
use arrow_schema::DataType;
use arrow_select::filter::filter_record_batch;
use proxima_collections::IndexVec;
use proxima_core::keys::keys;
use proxima_core::link::{LinkType, LinkTypeId};
use proxima_core::node::{NodeLocalId, NodeTypeId};
use rayon::prelude::*;

use crate::nodes::LoadedNodes;
use crate::parquet::read_chunks;
use crate::schema::{Backing, LinkTypeSpec, Schema, Side};
use crate::{LinkTypeReport, LoadError, Report};


/// One link type to build: its name, its two node types, and the dataset columns its pairs come from.
struct PairSource<'s> {
    name: String,
    from_type: NodeTypeId,
    to_type: NodeTypeId,
    file: &'s str,
    from_column: &'s str,
    to_column: &'s str,
    /// The node type whose own dataset `file` is: only its rows that became nodes make links.
    owner: Option<NodeTypeId>,
}


/// What one side of one row resolved to.
enum End {
    Found(NodeLocalId),
    Empty,
    Dangling,
}


pub(crate) fn load_links(
    dir: &Path,
    schema: &Schema,
    nodes: &LoadedNodes,
    report: &mut Report,
) -> Result<IndexVec<LinkTypeId, LinkType>, LoadError> {
    let mut link_types = IndexVec::new();

    for spec in &schema.link_types {
        for source in pair_sources(schema, nodes, spec)? {
            let (link_type, link_report) = load_link_type(dir, nodes, &source)?;

            link_types.push(link_type);
            report.link_types.push(link_report);
        }
    }

    Ok(link_types)
}


/// Where a link type's pairs come from: one source, or two for an intermediary object type.
fn pair_sources<'s>(
    schema: &'s Schema,
    nodes: &LoadedNodes,
    spec: &'s LinkTypeSpec,
) -> Result<Vec<PairSource<'s>>, LoadError> {
    let from_type = nodes.type_named(&spec.from_type)?;
    let to_type = nodes.type_named(&spec.to_type)?;

    let node_spec = |name: &str| {
        schema
            .node_types
            .iter()
            .find(|t| t.name == name)
            .ok_or_else(|| LoadError::UnknownNodeType(name.to_string()))
    };

    match &spec.backing {
        Backing::Dataset {
            file,
            from_column,
            to_column,
        } => Ok(vec![PairSource {
            name: spec.name.clone(),
            from_type,
            to_type,
            file,
            from_column,
            to_column,
            owner: None,
        }]),

        Backing::ForeignKey { side, property } => {
            let owner_name = match side {
                Side::From => &spec.from_type,
                Side::To => &spec.to_type,
            };
            let owner = node_spec(owner_name)?;

            // The owner's own key on its side, the foreign key on the other.
            let (from_column, to_column) = match side {
                Side::From => (owner.primary_key.as_str(), property.as_str()),
                Side::To => (property.as_str(), owner.primary_key.as_str()),
            };

            Ok(vec![PairSource {
                name: spec.name.clone(),
                from_type,
                to_type,
                file: &owner.file,
                from_column,
                to_column,
                owner: Some(nodes.type_named(owner_name)?),
            }])
        }

        Backing::Object {
            node_type,
            from_property,
            to_property,
        } => {
            let middle = nodes.type_named(node_type)?;
            let middle_spec = node_spec(node_type)?;

            Ok(vec![
                PairSource {
                    name: format!("{}.a", spec.name),
                    from_type,
                    to_type: middle,
                    file: &middle_spec.file,
                    from_column: from_property,
                    to_column: &middle_spec.primary_key,
                    owner: Some(middle),
                },
                PairSource {
                    name: format!("{}.b", spec.name),
                    from_type: middle,
                    to_type,
                    file: &middle_spec.file,
                    from_column: &middle_spec.primary_key,
                    to_column: to_property,
                    owner: Some(middle),
                },
            ])
        }
    }
}


fn load_link_type(
    dir: &Path,
    nodes: &LoadedNodes,
    source: &PairSource,
) -> Result<(LinkType, LinkTypeReport), LoadError> {
    let path = dir.join(source.file);
    let columns = [source.from_column, source.to_column];

    let mut report = LinkTypeReport {
        name: source.name.clone(),
        links: 0,
        empty: 0,
        dangling: 0,
    };
    let mut pairs = Vec::new();
    let mut row = 0;

    read_chunks(&path, &columns, |mut chunk| {
        let rows = chunk.num_rows();

        // A node type's own dataset: drop the rows the node step skipped, at the same positions.
        if let Some(owner) = source.owner {
            let kept = nodes.kept[owner].slice(row, rows);

            chunk = filter_record_batch(&chunk, &kept).map_err(|source| LoadError::Arrow {
                path: path.clone(),
                source,
            })?;
        }

        row += rows;

        let column = |name: &str| chunk.column_by_name(name).expect("read with both sides");
        let from = resolve(&path, nodes, source.from_type, column(source.from_column))?;
        let to = resolve(&path, nodes, source.to_type, column(source.to_column))?;

        for (from, to) in from.into_iter().zip(to) {
            match (from, to) {
                (End::Found(from), End::Found(to)) => pairs.push((from, to)),
                (End::Empty, _) | (_, End::Empty) => report.empty += 1,
                _ => report.dangling += 1,
            }
        }

        Ok(())
    })?;

    report.links = pairs.len() as u64;

    let link_type = LinkType::build(
        &source.name,
        source.from_type,
        source.to_type,
        nodes.map.count(source.from_type),
        nodes.map.count(source.to_type),
        &pairs,
    );

    Ok((link_type, report))
}


/// Every row's node of type `t`, by its key in `column`. The column is first cast to the type's key column type, so
/// keys written as text find integer keys; a value that can't be cast matches no node.
fn resolve(
    path: &Path,
    nodes: &LoadedNodes,
    t: NodeTypeId,
    column: &ArrayRef,
) -> Result<Vec<End>, LoadError> {
    let key_type: &DataType = nodes.node_types[t].key.values.data_type();
    let cast = arrow_cast::cast(column, key_type).map_err(|source| LoadError::Arrow {
        path: path.to_path_buf(),
        source,
    })?;

    let found = keys(&cast)
        .into_par_iter()
        .enumerate()
        .map(|(row, key)| {
            let Some(key) = key else {
                // Null after the cast but not before: a value that isn't a key of this type at all.
                return if column.is_valid(row) && !is_empty_text(column, row) {
                    End::Dangling
                } else {
                    End::Empty
                };
            };

            match nodes.keys.get(&nodes.node_types, &nodes.map, t, key) {
                Some(g) => End::Found(nodes.map.position(t, g)),
                None => End::Dangling,
            }
        })
        .collect();

    Ok(found)
}


fn is_empty_text(column: &ArrayRef, row: usize) -> bool {
    use arrow_array::cast::AsArray;

    column.data_type() == &DataType::Utf8 && column.as_string::<i32>().value(row).is_empty()
}
