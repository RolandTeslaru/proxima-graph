//! From a parsed GQL query to a plan over the graph.
//!
//! 1. `bind`: checks the query against the graph's schema and resolves its names to node and link types.
//! 2. Planning (next): the bound query to the steps that answer it.

pub mod bind;
