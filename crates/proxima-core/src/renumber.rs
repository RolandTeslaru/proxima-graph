//! Renumbering: the same graph with its nodes in a new order, such as `order::breadth_first_order`.
//!
//! Nodes only move within their own type, so every type keeps its count and its range of global numbers, and the
//! node type map stays as it is. What changes is each node's position within its type, so:
//!
//! 1. every type's key column and property columns are reordered (Arrow's `take`);
//! 2. every link type's tables are rebuilt with both ends renumbered, one link type at a time, each old table dropped
//!    as soon as its replacement is built;
//! 3. the primary key map is rebuilt from the reordered key columns.

use arrow_array::{ArrayRef, UInt32Array};
use arrow_select::take::take;
use proxima_collections::{Id, IndexVec};

use crate::graph::Graph;
use crate::keys::PrimaryKeyMap;
use crate::link::LinkType;
use crate::node::{NodeGlobalId, NodeLocalId, NodeTypeId};
use crate::property::PropertyColumn;


/// `graph` with its nodes in `order`: every node exactly once, each type's nodes in the order they should take.
pub fn renumber(graph: Graph, order: &[NodeGlobalId]) -> Graph {
    let map = &graph.node_type_mappings;
    assert_eq!(
        order.len(),
        map.len(),
        "the order has every node exactly once"
    );

    // Per type, its old positions in their new order; and the reverse, each old position's new one.
    let mut by_type: IndexVec<NodeTypeId, Vec<NodeLocalId>> =
        IndexVec::from_fn(graph.node_types.len(), |_| Vec::new());

    for &g in order {
        let (t, local) = map.get(g);

        by_type[t].push(local);
    }

    let new_position: IndexVec<NodeTypeId, Vec<NodeLocalId>> = by_type
        .iter()
        .map(|olds| {
            let mut new = vec![NodeLocalId::ZERO; olds.len()];

            for (position, old) in olds.iter().enumerate() {
                new[old.index()] = NodeLocalId::new(position);
            }

            new
        })
        .collect();

    let Graph {
        mut node_types,
        node_type_mappings,
        link_types,
        pk_map: old_keys,
    } = graph;

    // Every key changes position: the old map is rebuilt below, so free it now rather than at the end.
    drop(old_keys);

    for (t, node_type) in node_types.iter_mut().enumerate() {
        let olds = &by_type[NodeTypeId::new(t)];

        node_type.key = reordered(&node_type.key, olds);
        node_type.properties = node_type
            .properties
            .iter()
            .map(|p| reordered(p, olds))
            .collect();
    }

    let link_types = link_types
        .into_iter()
        .map(|link_type| renumbered_links(link_type, &new_position, &node_type_mappings))
        .collect();

    let mut pk_map = PrimaryKeyMap::with_capacity(node_type_mappings.len());

    for (t, node_type) in node_types.iter().enumerate() {
        let t = NodeTypeId::new(t);
        let first = node_type_mappings.first(t);

        for position in 0..node_type_mappings.count(t) {
            let local = NodeLocalId::new(position);

            pk_map.insert(t, node_type.key_at(local), local.to_global(first));
        }
    }

    Graph {
        node_types,
        node_type_mappings,
        link_types,
        pk_map,
    }
}


/// `column` with its rows in the order `olds` lists them.
fn reordered(column: &PropertyColumn, olds: &[NodeLocalId]) -> PropertyColumn {
    let indices = UInt32Array::from_iter_values(olds.iter().map(|old| old.index() as u32));
    let values: ArrayRef =
        take(&column.values, &indices, None).expect("every old position is a row of the column");

    PropertyColumn {
        name: column.name.clone(),
        kind: column.kind,
        values,
    }
}


/// `link_type` rebuilt with both ends of every link at their new positions.
fn renumbered_links(
    link_type: LinkType,
    new_position: &IndexVec<NodeTypeId, Vec<NodeLocalId>>,
    map: &crate::node::NodeTypeMap,
) -> LinkType {
    let from_new = &new_position[link_type.from_type];
    let to_new = &new_position[link_type.to_type];
    let mut pairs = Vec::with_capacity(link_type.forward.len());

    for row in 0..link_type.forward.rows() {
        let from = NodeLocalId::new(row);

        for &to in link_type.forward.neighbors(from) {
            pairs.push((from_new[from.index()], to_new[to.index()]));
        }
    }

    LinkType::build(
        &link_type.name,
        link_type.from_type,
        link_type.to_type,
        map.count(link_type.from_type),
        map.count(link_type.to_type),
        &pairs,
    )
}
