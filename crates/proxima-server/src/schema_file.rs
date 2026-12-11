//! The schema file: node types with their dataset and properties, link types with where their pairs come from.
//!
//! ```json
//! {
//!   "node_types": [
//!     {"name": "User", "file": "users.parquet", "primary_key": "nodeId", "properties": {"status": "string"}}
//!   ],
//!   "link_types": [
//!     {"name": "FOLLOWS", "from_type": "User", "to_type": "User",
//!      "backing": {"dataset": {"file": "follows.parquet", "a": "src", "b": "dst"}}},
//!     {"name": "USES", "from_type": "User", "to_type": "Device",
//!      "backing": {"foreign_key": {"side": "a", "property": "device_id"}}},
//!     {"name": "BOUGHT", "from_type": "User", "to_type": "Product",
//!      "backing": {"object": {"type": "Purchase", "a": "user_id", "b": "product_id"}}}
//!   ]
//! }
//! ```

use std::collections::BTreeMap;
use std::path::Path;

use proxima_core::property::PropertyKind;
use proxima_load::{Backing, LinkTypeSpec, NodeTypeSpec, Schema, Side};
use serde::Deserialize;


#[derive(Deserialize)]
struct SchemaFile {
    node_types: Vec<NodeTypeFile>,
    link_types: Vec<LinkTypeFile>,
}


#[derive(Deserialize)]
struct NodeTypeFile {
    name: String,
    file: String,
    primary_key: String,
    #[serde(default)]
    properties: BTreeMap<String, String>,
}


#[derive(Deserialize)]
struct LinkTypeFile {
    name: String,
    from_type: String,
    to_type: String,
    backing: BackingFile,
}


#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum BackingFile {
    Dataset {
        file: String,
        a: String,
        b: String,
    },
    ForeignKey {
        side: SideFile,
        property: String,
    },
    Object {
        #[serde(rename = "type")]
        node_type: String,
        a: String,
        b: String,
    },
}


#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum SideFile {
    A,
    B,
}


/// The schema in the file at `path`.
pub fn read(path: &Path) -> Result<Schema, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let file: SchemaFile =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;

    let node_types = file
        .node_types
        .into_iter()
        .map(|t| {
            let properties = t
                .properties
                .into_iter()
                .map(|(name, kind)| {
                    let kind = PropertyKind::named(&kind)
                        .ok_or_else(|| format!("{}.{name}: unknown kind `{kind}`", t.name))?;

                    Ok((name, kind))
                })
                .collect::<Result<_, String>>()?;

            Ok(NodeTypeSpec {
                name: t.name,
                file: t.file,
                primary_key: t.primary_key,
                properties,
            })
        })
        .collect::<Result<_, String>>()?;

    let link_types = file
        .link_types
        .into_iter()
        .map(|l| LinkTypeSpec {
            name: l.name,
            from_type: l.from_type,
            to_type: l.to_type,
            backing: match l.backing {
                BackingFile::Dataset { file, a, b } => Backing::Dataset {
                    file,
                    from_column: a,
                    to_column: b,
                },
                BackingFile::ForeignKey { side, property } => Backing::ForeignKey {
                    side: match side {
                        SideFile::A => Side::From,
                        SideFile::B => Side::To,
                    },
                    property,
                },
                BackingFile::Object { node_type, a, b } => Backing::Object {
                    node_type,
                    from_property: a,
                    to_property: b,
                },
            },
        })
        .collect();

    Ok(Schema {
        node_types,
        link_types,
    })
}
