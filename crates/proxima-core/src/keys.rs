use proxima_collections::Id;
use rustc_hash::{FxHashMap, FxHasher};
use std::collections::hash_map::Entry;
use std::hash::{Hash, Hasher};

use crate::node::*;

// Node Global Id -> Primary key
pub struct PrimaryKeys {
    bytes: Vec<u8>,
    starts: Vec<u64>,
}

impl PrimaryKeys {
    pub fn new() -> Self {
        Self {
            bytes: Vec::new(),
            starts: vec![0],
        }
    }

    pub fn push(&mut self, key: &[u8]) {
        self.bytes.extend_from_slice(key);
        self.starts.push(self.bytes.len() as u64);
    }

    pub fn get(&self, g: NodeGlobalId) -> &[u8] {
        let left = self.starts[g.index()] as usize;
        let right = self.starts[g.index() + 1] as usize;

        &self.bytes[left..right]
    }

    pub fn bytes(&self) -> usize {
        self.bytes.capacity() + self.starts.capacity() * 8
    }
}


/// (node type, primary key in dataset) → NodeGlobalId, keyed by a 64-bit hash. A lookup compares the stored key to rule out a
/// collision; the rare colliding keys go to a small second map.
#[derive(Default)]
pub struct PrimaryKeyMap {
    by_hash: FxHashMap<u64, NodeGlobalId>,
    collisions: FxHashMap<(NodeTypeId, Vec<u8>), NodeGlobalId>
}

fn hash(t: NodeTypeId, key: &[u8]) -> u64 {
    let mut h = FxHasher::default();
    t.hash(&mut h);
    key.hash(&mut h);
    h.finish()
}

impl PrimaryKeyMap {
    pub fn with_capacity(n: usize) -> Self {
        Self {
            by_hash: FxHashMap::with_capacity_and_hasher(n, Default::default()),
            collisions: FxHashMap::default()
        }
    }

    pub fn insert(&mut self, t: NodeTypeId, key: &[u8], g: NodeGlobalId) {
        match self.by_hash.entry(hash(t,key)) {
            Entry::Occupied(_) => {
                self.collisions.insert((t, key.to_vec()), g);
            },
            Entry::Vacant(slot) => {
                slot.insert(g);
            }
        }
    }


    pub fn get(
        &self,
        keys: &PrimaryKeys,
        map: &NodeTypeMap,
        t:  NodeTypeId,
        key: &[u8]
    ) -> Option<NodeGlobalId> {
        if let Some(&g) = self.by_hash.get(&hash(t, key)) {
            if map.type_of(g) == t && keys.get(g) == key {
                return Some(g);
            }
        }

        self.collisions
            .get(&(t, key.to_vec()))
            .copied()
    }

    pub fn bytes(&self) -> usize {
        self.by_hash.capacity() *(16 + 1) + self.collisions.len() * 64
    }
}
