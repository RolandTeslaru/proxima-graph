//! The graph: node types, link types and keys together. (In progress.)
use crate::keys::{Key, PrimaryKeyMap};
use crate::link::*;
use crate::node::*;
use crate::property::*;
use proxima_collections::IndexVec;

pub struct Graph {
    pub node_types: IndexVec<NodeTypeId, NodeType>,
    pub node_type_mappings: NodeTypeMap,
    pub link_types: IndexVec<LinkTypeId, LinkType>,
    pub pk_map: PrimaryKeyMap,
}
impl Graph {
    /// The node of type `t` whose primary key is `key`, if there is one.
    pub fn find(&self, t: NodeTypeId, key: Key) -> Option<NodeGlobalId> {
        self.pk_map
            .get(&self.node_types, &self.node_type_mappings, t, key)
    }

    pub fn node_count(&self) -> usize {
        self.node_type_mappings.len()
    }

    pub fn node_type_id(&self, name: &str) -> Option<NodeTypeId> {
        self.node_types.position(|t| t.name == name)
    }

    pub fn link_type_id(&self, name: &str) -> Option<LinkTypeId> {
        self.link_types.position(|t| t.name == name)
    }

    pub fn property_column(&self, t: NodeTypeId, name: &str) -> Option<&PropertyColumn> {
        self.node_types[t]
            .properties
            .iter()
            .find(|pc| pc.name == name)
    }

    /// For each node type, the tables a walk reads from a node of that type: the link types that start (forward) or
    /// end (backward) at that type. Types a link type doesn't touch never read its table.
    pub fn tables_by_type(
        &self,
        link_types: &[LinkTypeId],
        direction: Direction,
    ) -> IndexVec<NodeTypeId, Vec<&LinkTable>> {
        let mut out = IndexVec::from_fn(self.node_types.len(), |_| Vec::new());

        for &r in link_types {
            let rel = &self.link_types[r];
            if matches!(direction, Direction::Forward | Direction::Both) {
                out[rel.from_type].push(&rel.forward);
            }
            if matches!(direction, Direction::Backward | Direction::Both) {
                out[rel.to_type].push(&rel.backward);
            }
        }
        out
    }

    pub fn all_link_types(&self) -> Vec<LinkTypeId> {
        self.link_types.ids().collect()
    }

    // /// Memory held by each part, in bytes.
    // pub fn memory(&self) -> Vec<(String, usize)> {
    //     let mut out = vec![
    //         (
    //             "node_type::Map".to_string(),
    //             self.node_type_mappings.bytes(),
    //         ),
    //         ("primary keys".to_string(), self.keys.bytes()),
    //         ("key index".to_string(), self.key_index.bytes()),
    //     ];
    //     for r in &self.link_types {
    //         out.push((format!("link type {} (both tables)", r.name), r.bytes()));
    //     }
    //     for t in &self.node_types {
    //         let bytes: usize = t.properties.iter().map(Property::bytes).sum();
    //         out.push((format!("properties of {}", t.name), bytes));
    //     }
    //     out
    // }
}
