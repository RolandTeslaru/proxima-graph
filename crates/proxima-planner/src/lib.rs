//! From a checked GQL query (`proxima_gql::semantic_analyzer`) to its answer.
//!
//! | Module | Takes | Gives |
//! |---|---|---|
//! | `logical` | the checked query | what has to be computed: scans, filters, walks over links, what `RETURN` asks for |
//! | `physical` | the logical plan | how it runs: the order of the steps and the method for each, on DataFusion |

pub mod logical;
pub mod physical;
