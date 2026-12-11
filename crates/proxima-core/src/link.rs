use crate::node::*;
use proxima_collections::{Id, IndexVec, id};

// id!(LinkId(u32));
id!(LinkOffset(u32));
id!(LinkTypeId(u16));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Forward,
    Backward,
    Both,
}



/// One link type in one direction: each node's links side by side, and where each node's run of them offsets.
///
/// The links it's built from, for example FOLLOWS between four users (nodes 0–3):
///
/// | link | from | to |
/// |---|---|---|
/// | 0 | 0 | 1 |
/// | 1 | 0 | 2 |
/// | 2 | 3 | 0 |
///
/// `offsets`: one entry per node, plus an end. The slot where that node's links begin:
///
/// | `offsets` index (node) | 0 | 1 | 2 | 3 | end |
/// |---|---|---|---|---|---|
/// | value (first slot) | 0 | 2 | 2 | 2 | 3 |
///
/// `points_to` and `links`: one entry per link, grouped by the node it offsets from:
///
/// | slot | 0 | 1 | 2 |
/// |---|---|---|---|
/// | `points_to` (other end) | 1 | 2 | 0 |
/// | `links` (link number) | 0 | 1 | 2 |
///
/// Node 0's links are slots `offsets[0]..offsets[1]` = `0..2`; node 1's are `2..2`, none.
pub struct LinkTable {
    pub offsets: Vec<LinkOffset>,
    pub points_to: Vec<NodeLocalId>,
}

impl LinkTable {
    /// Builds from (from, to) pairs, in two passes over them: count each node's links, then place them. Takes an
    /// iterator so the backward table can be built from the same pairs flipped, without a reversed copy.
    pub fn build(
        rows: usize,
        pairs: impl ExactSizeIterator<Item = (NodeLocalId, NodeLocalId)> + Clone,
    ) -> Self {
        let mut offsets = vec![LinkOffset::new(0); rows + 1];

        for (from, _) in pairs.clone() {
            offsets[from.index() + 1].0 += 1;
        }

        for i in 0..rows {
            offsets[i + 1].0 += offsets[i].0;
        }

        let mut next = offsets.clone();
        let mut points_to = vec![NodeLocalId::new(0); pairs.len()];

        for (from, to) in pairs {
            let at = next[from.index()].index();
            points_to[at] = to;
            next[from.index()].0 += 1;
        }

        Self { offsets, points_to }
    }

    /// The slots of `points_to` and `links` holding `node`'s links.
    #[inline]
    pub fn range(&self, node: NodeLocalId) -> std::ops::Range<usize> {
        let left = self.offsets[node.index()].index();
        let right = self.offsets[node.index() + 1].index();

        left..right
    }

    #[inline]
    pub fn neighbors(&self, node: NodeLocalId) -> &[NodeLocalId] {
        &self.points_to[self.range(node)]
    }

    /// How many links `node` has in this table.
    #[inline]
    pub fn degree(&self, node: NodeLocalId) -> usize {
        self.range(node).len()
    }

    /// How many nodes the table has a row for.
    pub fn rows(&self) -> usize {
        self.offsets.len() - 1
    }

    /// How many links the table holds.
    pub fn len(&self) -> usize {
        self.points_to.len()
    }

    pub fn is_empty(&self) -> bool {
        self.points_to.is_empty()
    }

    pub fn bytes(&self) -> usize {
        let offsets = self.offsets.capacity() * size_of::<LinkOffset>();
        let points_to = self.points_to.capacity() * size_of::<NodeLocalId>();

        offsets + points_to
    }
}


/// One link type: which node types it connects, and its two tables.
pub struct LinkType {
    pub name: String,
    pub from_type: NodeTypeId,
    pub to_type: NodeTypeId,
    pub forward: LinkTable,
    pub backward: LinkTable,
}


impl LinkType {
    /// Builds both tables from (from position, to position) pairs. `from_count` and `to_count` are the two
    /// node types' node counts.
    pub fn build(
        name: &str,
        from_type: NodeTypeId,
        to_type: NodeTypeId,
        from_count: usize,
        to_count: usize,
        pairs: &[(NodeLocalId, NodeLocalId)],
    ) -> Self {
        let forward = LinkTable::build(from_count, pairs.iter().copied());
        let backward = LinkTable::build(to_count, pairs.iter().map(|&(from, to)| (to, from)));

        Self {
            name: name.to_string(),
            from_type,
            to_type,
            forward,
            backward,
        }
    }

    pub fn bytes(&self) -> usize {
        self.forward.bytes() + self.backward.bytes()
    }
}
