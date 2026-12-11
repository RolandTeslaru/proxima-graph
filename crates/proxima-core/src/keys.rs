//! Primary keys: the values Quarry identifies objects by, and the map from a key back to its node.
//!
//! A node type's keys are its key column (`NodeType::key`), an `Int64` or `Utf8` Arrow array in `NodeLocalId` order:
//! node → key is one read. `PrimaryKeyMap` goes the other way, (node type, key) → node, storing only a hash and the
//! node, and checking the key column to rule out a hash collision.

use std::collections::hash_map::Entry;
use std::hash::{Hash, Hasher};

use arrow_array::Array;
use arrow_array::cast::AsArray;
use arrow_array::types::Int64Type;
use arrow_schema::DataType;
use proxima_collections::{Id, IndexVec};
use rustc_hash::{FxHashMap, FxHasher};

use crate::node::{NodeGlobalId, NodeLocalId, NodeType, NodeTypeId, NodeTypeMap};


/// A primary key value. Integer keys stay integers and text keys stay text, so `205` and `"205"` are different keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key<'a> {
    Int(i64),
    Text(&'a str),
}


/// Every row's key in a key column: `Int64` or `Utf8`. A null or an empty string is no key.
pub fn keys(column: &dyn Array) -> Vec<Option<Key<'_>>> {
    match column.data_type() {
        DataType::Int64 => column
            .as_primitive::<Int64Type>()
            .iter()
            .map(|n| n.map(Key::Int))
            .collect(),

        DataType::Utf8 => column
            .as_string::<i32>()
            .iter()
            .map(|s| s.filter(|s| !s.is_empty()).map(Key::Text))
            .collect(),

        other => unreachable!("key columns are Int64 or Utf8, not {other}"),
    }
}


/// The key at `row` of a key column, which has one there (rows without a key are never loaded).
pub fn key_at(column: &dyn Array, row: usize) -> Key<'_> {
    match column.data_type() {
        DataType::Int64 => Key::Int(column.as_primitive::<Int64Type>().value(row)),
        DataType::Utf8 => Key::Text(column.as_string::<i32>().value(row)),
        other => unreachable!("key columns are Int64 or Utf8, not {other}"),
    }
}


/// (node type, primary key) → node, keyed by a 64-bit hash. A lookup checks the key column to rule out a collision;
/// the rare nodes whose hash was already taken are kept in a short list and checked one by one.
#[derive(Default)]
pub struct PrimaryKeyMap {
    by_hash: FxHashMap<u64, NodeGlobalId>,
    collisions: Vec<NodeGlobalId>,
}


fn hash(t: NodeTypeId, key: Key) -> u64 {
    let mut h = FxHasher::default();

    t.hash(&mut h);
    key.hash(&mut h);

    h.finish()
}


impl PrimaryKeyMap {
    pub fn with_capacity(n: usize) -> Self {
        Self {
            by_hash: FxHashMap::with_capacity_and_hasher(n, Default::default()),
            collisions: Vec::new(),
        }
    }


    /// The map of every node's key, from each node type's key column.
    pub fn build(node_types: &IndexVec<NodeTypeId, NodeType>, nodes: &NodeTypeMap) -> Self {
        let mut map = Self::with_capacity(nodes.len());

        for (t, node_type) in node_types.iter_ids() {
            let first = nodes.first(t);

            for position in 0..nodes.count(t) {
                let local = NodeLocalId::new(position);

                map.insert(t, node_type.key_at(local), local.to_global(first));
            }
        }

        map
    }


    pub fn insert(&mut self, t: NodeTypeId, key: Key, g: NodeGlobalId) {
        let slot = self.by_hash.entry(hash(t, key));

        match slot {
            Entry::Occupied(_) => self.collisions.push(g),
            Entry::Vacant(slot) => {
                slot.insert(g);
            }
        }
    }


    /// The node of type `t` whose key is `key`, if there is one. `node_types` and `nodes` are the graph's, for
    /// checking a candidate's type and key.
    pub fn get(
        &self,
        node_types: &IndexVec<NodeTypeId, NodeType>,
        nodes: &NodeTypeMap,
        t: NodeTypeId,
        key: Key,
    ) -> Option<NodeGlobalId> {
        let is_it = |g: NodeGlobalId| {
            let (found, local) = nodes.get(g);

            found == t && node_types[found].key_at(local) == key
        };

        if let Some(&g) = self.by_hash.get(&hash(t, key))
            && is_it(g)
        {
            return Some(g);
        }

        self.collisions.iter().copied().find(|&g| is_it(g))
    }


    pub fn bytes(&self) -> usize {
        // hashbrown: the (u64, u64) entry plus one control byte per slot.
        let slots = self.by_hash.capacity() * (size_of::<(u64, NodeGlobalId)>() + 1);

        slots + self.collisions.capacity() * size_of::<NodeGlobalId>()
    }
}
