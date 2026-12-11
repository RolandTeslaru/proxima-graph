//! Nodes: their three numbers, and the map from a node's global number to its type and its position in that type.
//!
//! Every node has:
//!
//! 1. a `NodeTypeId`: which node type it is;
//! 2. a `NodeGlobalId`: its number across all types, in the order nodes were added;
//! 3. a `NodeLocalId`: its position within its own type, which link tables and property columns are indexed by.

pub use proxima_collections::{Id, IndexVec, id};

use crate::keys::Key;
use crate::property::*;

id!(
    /// A node type's number.
    NodeTypeId(u16)
);

id!(
    /// A node's number across all node types, in the order nodes were added.
    NodeGlobalId(u64)
);

impl NodeGlobalId {
    #[inline]
    pub fn to_local(self, first: NodeGlobalId) -> NodeLocalId {
        NodeLocalId::new(self.index() - first.index())
    }
}

id!(
    /// A node's position within its own node type. Link tables and property columns are indexed by it; it means
    /// nothing without its `NodeTypeId`.
    NodeLocalId(u32)
);

impl NodeLocalId {
    #[inline]
    pub fn to_global(self, first: NodeGlobalId) -> NodeGlobalId {
        NodeGlobalId::new(first.index() + self.index())
    }
}


pub struct NodeType {
    pub name: String,
    pub primary_key_column: String,
    pub key: PropertyColumn,
    pub properties: Vec<PropertyColumn>,
}


impl NodeType {
    /// The primary key of the node at `local`.
    #[inline]
    pub fn key_at(&self, local: NodeLocalId) -> Key<'_> {
        crate::keys::key_at(&self.key.values, local.index())
    }
}


/// Which type each node is, and where each type's nodes start.
///
/// Nodes are pushed one type after another, so each type owns one contiguous range of global numbers,
/// `first(t) .. first(t) + count(t)`. A node's position within its type is its global number minus its type's first,
/// and its type is one 2-byte read.
#[derive(Default)]
pub struct NodeTypeMap {
    types: Vec<NodeTypeId>,
    counts: IndexVec<NodeTypeId, usize>,
    firsts: IndexVec<NodeTypeId, NodeGlobalId>,
}


impl NodeTypeMap {
    pub fn new(type_count: usize) -> Self {
        Self {
            types: Vec::new(),
            counts: IndexVec::filled(type_count, 0),
            firsts: IndexVec::filled(type_count, NodeGlobalId(0)),
        }
    }


    /// The map of a graph whose types have `counts` nodes each, every type's nodes together, in type order.
    pub fn from_counts(counts: &[usize]) -> Self {
        let mut map = Self::new(counts.len());

        map.reserve(counts.iter().sum());

        for (t, &count) in counts.iter().enumerate() {
            for _ in 0..count {
                map.push(NodeTypeId::new(t));
            }
        }

        map
    }


    pub fn reserve(&mut self, additional: usize) {
        self.types.reserve(additional);
    }


    /// Adds a node of type `t` and returns its global number and its position within `t`. Panics if `t` is full, or
    /// if another type's nodes were pushed since `t`'s last one, which would break `t`'s contiguous range.
    pub fn push(&mut self, t: NodeTypeId) -> (NodeGlobalId, NodeLocalId) {
        let local = self.counts[t];
        let position = NodeLocalId::new(local);
        let global = NodeGlobalId::new(self.types.len());

        if local == 0 {
            self.firsts[t] = global;
        } else {
            assert_eq!(
                self.types.last(),
                Some(&t),
                "nodes of a type must be pushed together"
            );
        }

        self.counts[t] += 1;
        self.types.push(t);

        (global, position)
    }


    #[inline]
    pub fn type_of(&self, g: NodeGlobalId) -> NodeTypeId {
        self.types[g.index()]
    }


    /// The type of global node `g`, and its position within that type.
    #[inline]
    pub fn get(&self, g: NodeGlobalId) -> (NodeTypeId, NodeLocalId) {
        let t = self.type_of(g);

        (t, self.position(t, g))
    }


    /// The position within `t` of global node `g`, which must be of type `t`.
    #[inline]
    pub fn position(&self, t: NodeTypeId, g: NodeGlobalId) -> NodeLocalId {
        let offset = g.index() - self.firsts[t].index();

        NodeLocalId::new(offset)
    }


    /// The global number of `t`'s first node.
    #[inline]
    pub fn first(&self, t: NodeTypeId) -> NodeGlobalId {
        self.firsts[t]
    }


    /// How many nodes of type `t` there are.
    pub fn count(&self, t: NodeTypeId) -> usize {
        self.counts[t]
    }


    /// How many nodes there are, of every type.
    pub fn len(&self) -> usize {
        self.types.len()
    }


    pub fn is_empty(&self) -> bool {
        self.types.is_empty()
    }


    pub fn bytes(&self) -> usize {
        let types = self.types.capacity() * size_of::<NodeTypeId>();
        let per_type = self.counts.len() * (size_of::<usize>() + size_of::<NodeGlobalId>());

        types + per_type
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    const USER: NodeTypeId = NodeTypeId(0);
    const DEVICE: NodeTypeId = NodeTypeId(1);


    #[test]
    fn each_type_numbers_its_nodes_from_zero() {
        let mut map = NodeTypeMap::new(2);

        let ana = map.push(USER);
        let ben = map.push(USER);
        let phone = map.push(DEVICE);

        assert_eq!(ana, (NodeGlobalId(0), NodeLocalId(0)));
        assert_eq!(ben, (NodeGlobalId(1), NodeLocalId(1)));
        assert_eq!(phone, (NodeGlobalId(2), NodeLocalId(0)));
    }


    #[test]
    fn a_global_number_finds_its_type_and_position() {
        let mut map = NodeTypeMap::new(2);

        map.push(USER);
        map.push(USER);
        map.push(DEVICE);
        map.push(DEVICE);

        assert_eq!(map.get(NodeGlobalId(3)), (DEVICE, NodeLocalId(1)));
        assert_eq!(map.first(DEVICE), NodeGlobalId(2));
        assert_eq!(map.count(USER), 2);
        assert_eq!(map.len(), 4);
    }


    #[test]
    #[should_panic(expected = "nodes of a type must be pushed together")]
    fn a_type_cannot_be_split() {
        let mut map = NodeTypeMap::new(2);

        map.push(USER);
        map.push(DEVICE);
        map.push(USER);
    }
}
