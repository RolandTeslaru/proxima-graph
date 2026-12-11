use crate::graph::*;
use crate::link::*;
use crate::node::*;
use proxima_collections::{Bitset, IndexVec};

pub fn breadth_first_order(graph: &Graph) -> Vec<NodeGlobalId> {
    let n: usize = graph.node_count();
    let map = &graph.node_type_mappings;

    let mut tables: IndexVec<NodeTypeId, Vec<(&LinkTable, NodeGlobalId, NodeGlobalId)>> =
        IndexVec::from_fn(graph.node_types.len(), |_| Vec::new());

    for rel in &graph.link_types {
        let from = map.first(rel.from_type);
        let to = map.first(rel.to_type);

        tables[rel.from_type].push((&rel.forward, from, to));
        tables[rel.to_type].push((&rel.backward, to, from));
    }

    let degrees: IndexVec<NodeGlobalId, usize> = IndexVec::from_fn(n, |g| {
        let (t, local) = map.get(g);

        tables[t]
            .iter()
            .map(|(table, _, _)| table.degree(local))
            .sum::<usize>()
    });

    let mut seeds: Vec<NodeGlobalId> = degrees.ids().collect();
    seeds.sort_unstable_by_key(|&g| std::cmp::Reverse(degrees[g]));

    drop(degrees);

    let mut seen = Bitset::new(n);
    let mut order: Vec<NodeGlobalId> = Vec::with_capacity(n);
    let mut head = 0;

    for s in seeds {
        if seen.get(s.index()) {
            continue;
        }

        seen.set(s.index());
        order.push(s);

        while head < order.len() {
            let u = order[head];
            head += 1;
            for &(t, first_local, other_first) in &tables[map.type_of(u)] {
                for &v in t.neighbors(u.to_local(first_local)) {
                    let v = v.to_global(other_first);

                    if !seen.get(v.index()) {
                        seen.set(v.index());
                        order.push(v);
                    }
                }
            }
        }
    }

    order
}
