//! What to load: Quarry's object types and link types, and where their data is.

use proxima_core::property::PropertyKind;


/// The node types and link types to load.
pub struct Schema {
    pub node_types: Vec<NodeTypeSpec>,
    pub link_types: Vec<LinkTypeSpec>,
}


/// An object type: its dataset, its primary key column, and the properties searches use.
pub struct NodeTypeSpec {
    pub name: String,
    /// The Parquet file, relative to the data directory.
    pub file: String,
    pub primary_key: String,
    pub properties: Vec<(String, PropertyKind)>,
}


/// A link type between two node types: side a (`from_type`) and side b (`to_type`), and where its pairs come from.
pub struct LinkTypeSpec {
    pub name: String,
    pub from_type: String,
    pub to_type: String,
    pub backing: Backing,
}


/// Where a link type's pairs come from, as Quarry defines link types.
pub enum Backing {
    /// A join dataset with one column per side, holding that side's primary key.
    Dataset {
        file: String,
        from_column: String,
        to_column: String,
    },

    /// A property on one side's object type holding the other side's primary key.
    ForeignKey { side: Side, property: String },

    /// An intermediary object type with one property per side holding that side's primary key. Loaded as nodes of
    /// its own, it makes two link types: `<name>.a` (from side → intermediary) and `<name>.b` (intermediary → to side).
    Object {
        node_type: String,
        from_property: String,
        to_property: String,
    },
}


#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// Side a: the link type's `from_type`.
    From,
    /// Side b: the link type's `to_type`.
    To,
}
