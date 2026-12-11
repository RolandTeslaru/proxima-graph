//! Snapshots: a loaded graph written to disk, and read back instead of loading the Parquet datasets again.
//!
//! A snapshot is a folder, `<name>.proxima/`:
//!
//! - `graph.proxima`, our own format: a 64-byte header, then every link table's `offsets` and `points_to` as their
//!   bytes in memory, each 64-byte aligned, then a JSON manifest describing the graph and where each array is, with
//!   a checksum per array;
//! - `<n>.arrow`, one per node type, numbered in type order (names may hold characters a file name can't): its key
//!   column and property columns, in Arrow's own file format (IPC).
//!
//! The primary key map isn't stored: it's rebuilt from the key columns. Neither is the node type map, which follows
//! from each type's count.
//!
//! Writing goes to `<name>.proxima.partial/` and is renamed into place once every file is on disk, so a crash
//! mid-write never leaves a broken snapshot under the real name. Reading checks the header, every checksum and the
//! shape of every table before building anything from it.

use std::fs::{self, File};
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow_array::{ArrayRef, RecordBatch};
use arrow_ipc::reader::FileReader;
use arrow_ipc::writer::FileWriter;
use arrow_schema::{ArrowError, Field, Schema};
use bytemuck::{Pod, Zeroable};
use proxima_collections::{Id, IndexVec};
use proxima_core::graph::Graph;
use proxima_core::keys::PrimaryKeyMap;
use proxima_core::link::{LinkOffset, LinkTable, LinkType};
use proxima_core::node::{NodeLocalId, NodeType, NodeTypeId, NodeTypeMap};
use proxima_core::property::{PropertyColumn, PropertyKind};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

const MAGIC: &[u8; 8] = b"PROXIMA\0";
const VERSION: u32 = 1;
const HEADER: usize = 64;
/// Every array starts at a multiple of this, so it can later be mapped and read in place.
const ALIGN: u64 = 64;
const GRAPH_FILE: &str = "graph.proxima";


#[derive(Debug, thiserror::Error)]
pub enum SnapshotError {
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },

    #[error("{path}: not a ProximaDB snapshot")]
    NotASnapshot { path: PathBuf },

    #[error("{path}: snapshot format {found}, but this version reads {VERSION}")]
    Version { path: PathBuf, found: u32 },

    #[error("{path}: corrupt: {what}")]
    Corrupt { path: PathBuf, what: String },

    #[error("{path}: {source}")]
    Arrow { path: PathBuf, source: ArrowError },
}


/// What `graph.proxima` says about the graph: everything except the arrays themselves.
#[derive(Serialize, Deserialize)]
struct Manifest {
    node_types: Vec<NodeTypeEntry>,
    link_types: Vec<LinkTypeEntry>,
}


#[derive(Serialize, Deserialize)]
struct NodeTypeEntry {
    name: String,
    count: usize,
    primary_key: String,
    /// The key column first, then the properties, in the type's Arrow file.
    columns: Vec<ColumnEntry>,
    file: String,
}


#[derive(Serialize, Deserialize)]
struct ColumnEntry {
    name: String,
    kind: String,
}


#[derive(Serialize, Deserialize)]
struct LinkTypeEntry {
    name: String,
    from_type: usize,
    to_type: usize,
    forward: TableEntry,
    backward: TableEntry,
}


#[derive(Serialize, Deserialize)]
struct TableEntry {
    offsets: Section,
    points_to: Section,
}


/// One array in `graph.proxima`: where it starts, how many elements it has, and the CRC-32 of its bytes.
#[derive(Serialize, Deserialize)]
struct Section {
    at: u64,
    len: u64,
    crc: u32,
}


// ---------------------------------------------------------------- writing


/// Writes `graph` as a snapshot at `dir` (`<name>.proxima`), replacing one already there.
pub fn write(graph: &Graph, dir: &Path) -> Result<(), SnapshotError> {
    let partial = PathBuf::from(format!("{}.partial", dir.display()));

    if partial.exists() {
        fs::remove_dir_all(&partial).map_err(io(&partial))?;
    }

    fs::create_dir_all(&partial).map_err(io(&partial))?;

    let node_types = write_columns(graph, &partial)?;
    write_tables(graph, &partial, node_types)?;

    if dir.exists() {
        fs::remove_dir_all(dir).map_err(io(dir))?;
    }

    fs::rename(&partial, dir).map_err(io(dir))
}


/// One Arrow file per node type: its key column, then its properties.
fn write_columns(graph: &Graph, dir: &Path) -> Result<Vec<NodeTypeEntry>, SnapshotError> {
    let mut entries = Vec::with_capacity(graph.node_types.len());

    for (t, node_type) in graph.node_types.iter_ids() {
        let file_name = format!("{}.arrow", t.index());
        let path = dir.join(&file_name);

        let columns: Vec<&PropertyColumn> = std::iter::once(&node_type.key)
            .chain(&node_type.properties)
            .collect();

        let fields: Vec<Field> = columns
            .iter()
            .map(|c| Field::new(&c.name, c.values.data_type().clone(), true))
            .collect();
        let arrays: Vec<ArrayRef> = columns.iter().map(|c| c.values.clone()).collect();

        let arrow = |source| SnapshotError::Arrow {
            path: path.clone(),
            source,
        };

        let batch = RecordBatch::try_new(Arc::new(Schema::new(fields)), arrays).map_err(arrow)?;
        let file = File::create(&path).map_err(io(&path))?;
        let mut writer =
            FileWriter::try_new(BufWriter::new(file), &batch.schema()).map_err(arrow)?;

        writer.write(&batch).map_err(arrow)?;
        writer.finish().map_err(arrow)?;

        let file = writer
            .into_inner()
            .map_err(arrow)?
            .into_inner()
            .map_err(|e| io(&path)(e.into_error()))?;
        file.sync_all().map_err(io(&path))?;

        entries.push(NodeTypeEntry {
            name: node_type.name.clone(),
            count: graph.node_type_mappings.count(t),
            primary_key: node_type.primary_key_column.clone(),
            columns: columns
                .iter()
                .map(|c| ColumnEntry {
                    name: c.name.clone(),
                    kind: c.kind.name().to_string(),
                })
                .collect(),
            file: file_name,
        });
    }

    Ok(entries)
}


/// `graph.proxima`: the header (written last, once the manifest's place is known), the link tables, the manifest.
fn write_tables(
    graph: &Graph,
    dir: &Path,
    node_types: Vec<NodeTypeEntry>,
) -> Result<(), SnapshotError> {
    let path = dir.join(GRAPH_FILE);
    let file = File::create(&path).map_err(io(&path))?;
    let mut out = Out {
        writer: BufWriter::new(file),
        at: 0,
        path: &path,
    };

    out.bytes(&[0; HEADER])?;

    let mut link_types = Vec::with_capacity(graph.link_types.len());

    for link_type in &graph.link_types {
        let mut table = |table: &LinkTable| -> Result<TableEntry, SnapshotError> {
            Ok(TableEntry {
                offsets: out.section(&table.offsets)?,
                points_to: out.section(&table.points_to)?,
            })
        };

        link_types.push(LinkTypeEntry {
            name: link_type.name.clone(),
            from_type: link_type.from_type.index(),
            to_type: link_type.to_type.index(),
            forward: table(&link_type.forward)?,
            backward: table(&link_type.backward)?,
        });
    }

    let manifest = serde_json::to_vec(&Manifest {
        node_types,
        link_types,
    })
    .expect("the manifest is plain data");

    out.align()?;

    let manifest_at = out.at;

    out.bytes(&manifest)?;

    let mut header = Vec::with_capacity(HEADER);
    header.extend_from_slice(MAGIC);
    header.extend_from_slice(&VERSION.to_le_bytes());
    header.extend_from_slice(&[0; 4]);
    header.extend_from_slice(&manifest_at.to_le_bytes());
    header.extend_from_slice(&(manifest.len() as u64).to_le_bytes());
    header.extend_from_slice(&crc32fast::hash(&manifest).to_le_bytes());
    header.resize(HEADER, 0);

    let mut file = out
        .writer
        .into_inner()
        .map_err(|e| io(&path)(e.into_error()))?;

    file.seek(SeekFrom::Start(0)).map_err(io(&path))?;
    file.write_all(&header).map_err(io(&path))?;
    file.sync_all().map_err(io(&path))
}


/// A file being written, and how many bytes are in it so far.
struct Out<'p> {
    writer: BufWriter<File>,
    at: u64,
    path: &'p Path,
}


impl Out<'_> {
    fn bytes(&mut self, bytes: &[u8]) -> Result<(), SnapshotError> {
        self.writer.write_all(bytes).map_err(io(self.path))?;
        self.at += bytes.len() as u64;

        Ok(())
    }


    fn align(&mut self) -> Result<(), SnapshotError> {
        let padding = (ALIGN - self.at % ALIGN) % ALIGN;

        self.bytes(&vec![0; padding as usize])
    }


    /// Writes `values` as their bytes in memory, aligned, and returns where they are.
    fn section<T: Pod>(&mut self, values: &[T]) -> Result<Section, SnapshotError> {
        self.align()?;

        let bytes: &[u8] = bytemuck::cast_slice(values);
        let section = Section {
            at: self.at,
            len: values.len() as u64,
            crc: crc32fast::hash(bytes),
        };

        self.bytes(bytes)?;

        Ok(section)
    }
}


// ---------------------------------------------------------------- reading


/// The graph in the snapshot at `dir`.
pub fn read(dir: &Path) -> Result<Graph, SnapshotError> {
    let path = dir.join(GRAPH_FILE);
    let mut file = File::open(&path).map_err(io(&path))?;

    let manifest = read_manifest(&mut file, &path)?;
    let counts: Vec<usize> = manifest.node_types.iter().map(|t| t.count).collect();
    let node_type_mappings = NodeTypeMap::from_counts(&counts);

    let node_types = manifest
        .node_types
        .iter()
        .map(|entry| read_node_type(dir, entry))
        .collect::<Result<IndexVec<NodeTypeId, NodeType>, _>>()?;

    let mut link_types = IndexVec::new();

    for entry in &manifest.link_types {
        let corrupt = |what: String| SnapshotError::Corrupt {
            path: path.clone(),
            what: format!("{}: {what}", entry.name),
        };

        let from_type = NodeTypeId::try_new(entry.from_type).filter(|t| t.index() < counts.len());
        let to_type = NodeTypeId::try_new(entry.to_type).filter(|t| t.index() < counts.len());
        let (Some(from_type), Some(to_type)) = (from_type, to_type) else {
            return Err(corrupt("an unknown node type".to_string()));
        };

        let (from_count, to_count) = (counts[from_type.index()], counts[to_type.index()]);
        let forward =
            read_table(&mut file, &path, &entry.forward, from_count, to_count).map_err(corrupt)?;
        let backward =
            read_table(&mut file, &path, &entry.backward, to_count, from_count).map_err(corrupt)?;

        link_types.push(LinkType {
            name: entry.name.clone(),
            from_type,
            to_type,
            forward,
            backward,
        });
    }

    let pk_map = PrimaryKeyMap::build(&node_types, &node_type_mappings);

    Ok(Graph {
        node_types,
        node_type_mappings,
        link_types,
        pk_map,
    })
}


fn read_manifest(file: &mut File, path: &Path) -> Result<Manifest, SnapshotError> {
    let mut header = [0u8; HEADER];

    file.read_exact(&mut header)
        .map_err(|_| SnapshotError::NotASnapshot {
            path: path.to_path_buf(),
        })?;

    if &header[0..8] != MAGIC {
        return Err(SnapshotError::NotASnapshot {
            path: path.to_path_buf(),
        });
    }

    let number = |range: std::ops::Range<usize>| {
        u64::from_le_bytes(header[range].try_into().expect("8 bytes"))
    };
    let version = u32::from_le_bytes(header[8..12].try_into().expect("4 bytes"));

    if version != VERSION {
        return Err(SnapshotError::Version {
            path: path.to_path_buf(),
            found: version,
        });
    }

    let (at, len) = (number(16..24), number(24..32));
    let crc = u32::from_le_bytes(header[32..36].try_into().expect("4 bytes"));
    let corrupt = |what: &str| SnapshotError::Corrupt {
        path: path.to_path_buf(),
        what: what.to_string(),
    };

    let mut manifest = vec![0u8; len as usize];

    file.seek(SeekFrom::Start(at)).map_err(io(path))?;
    file.read_exact(&mut manifest)
        .map_err(|_| corrupt("the manifest is cut short"))?;

    if crc32fast::hash(&manifest) != crc {
        return Err(corrupt("the manifest's checksum doesn't match"));
    }

    serde_json::from_slice(&manifest)
        .map_err(|e| corrupt(&format!("the manifest can't be read: {e}")))
}


fn read_node_type(dir: &Path, entry: &NodeTypeEntry) -> Result<NodeType, SnapshotError> {
    let path = dir.join(&entry.file);
    let file = File::open(&path).map_err(io(&path))?;
    let arrow = |source| SnapshotError::Arrow {
        path: path.clone(),
        source,
    };
    let corrupt = |what: String| SnapshotError::Corrupt {
        path: path.clone(),
        what,
    };

    let reader = FileReader::try_new(file, None).map_err(arrow)?;
    let schema = reader.schema();
    let batches: Vec<RecordBatch> = reader.collect::<Result<_, _>>().map_err(arrow)?;
    let batch = arrow_select::concat::concat_batches(&schema, &batches).map_err(arrow)?;

    if batch.num_columns() != entry.columns.len() || batch.num_rows() != entry.count {
        return Err(corrupt(format!(
            "expected {} rows of {} columns",
            entry.count,
            entry.columns.len()
        )));
    }

    let mut columns = entry
        .columns
        .iter()
        .zip(batch.columns())
        .map(|(column, values)| {
            let kind = PropertyKind::named(&column.kind)
                .ok_or_else(|| corrupt(format!("unknown kind {}", column.kind)))?;

            Ok(PropertyColumn {
                name: column.name.clone(),
                kind,
                values: values.clone(),
            })
        });

    let key = columns
        .next()
        .ok_or_else(|| corrupt("no key column".to_string()))??;
    let properties = columns.collect::<Result<Vec<_>, SnapshotError>>()?;

    Ok(NodeType {
        name: entry.name.clone(),
        primary_key_column: entry.primary_key.clone(),
        key,
        properties,
    })
}


/// A link table whose rows are `rows` nodes, pointing at `targets` nodes, checked before it's trusted: the right
/// sizes, matching checksums, offsets from 0 that never decrease and end at the link count, targets in range.
fn read_table(
    file: &mut File,
    path: &Path,
    entry: &TableEntry,
    rows: usize,
    targets: usize,
) -> Result<LinkTable, String> {
    if entry.offsets.len != rows as u64 + 1 {
        return Err(format!("{} offsets for {rows} nodes", entry.offsets.len));
    }

    let offsets: Vec<LinkOffset> = read_section(file, path, &entry.offsets)?;
    let points_to: Vec<NodeLocalId> = read_section(file, path, &entry.points_to)?;

    let starts_at_zero = offsets.first().is_some_and(|o| o.index() == 0);
    let never_decreases = offsets.windows(2).all(|pair| pair[0] <= pair[1]);
    let ends_at_count = offsets.last().is_some_and(|o| o.index() == points_to.len());

    if !(starts_at_zero && never_decreases && ends_at_count) {
        return Err("offsets out of order".to_string());
    }

    if points_to.par_iter().any(|target| target.index() >= targets) {
        return Err(format!(
            "a link points past the {targets} nodes of its type"
        ));
    }

    Ok(LinkTable { offsets, points_to })
}


/// The `len` values of `T` at `at`, read straight into their memory, and checked against their CRC.
fn read_section<T: Pod + Zeroable>(
    file: &mut File,
    path: &Path,
    section: &Section,
) -> Result<Vec<T>, String> {
    let len = usize::try_from(section.len)
        .map_err(|_| "an array too large for this machine".to_string())?;
    let mut values = vec![T::zeroed(); len];

    file.seek(SeekFrom::Start(section.at))
        .map_err(|e| format!("{}: {e}", path.display()))?;
    file.read_exact(bytemuck::cast_slice_mut(&mut values))
        .map_err(|_| "an array is cut short".to_string())?;

    if crc32fast::hash(bytemuck::cast_slice(&values)) != section.crc {
        return Err("an array's checksum doesn't match".to_string());
    }

    Ok(values)
}


fn io(path: &Path) -> impl Fn(std::io::Error) -> SnapshotError + '_ {
    move |source| SnapshotError::Io {
        path: path.to_path_buf(),
        source,
    }
}
