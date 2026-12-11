//! Reading Parquet: only the columns asked for, as Arrow record batches: the whole file at once, or in chunks.

use std::fs::File;
use std::path::Path;

use arrow_array::{RecordBatch, RecordBatchReader};
use arrow_schema::ArrowError;
use arrow_select::concat::concat_batches;
use parquet::arrow::ProjectionMask;
use parquet::arrow::arrow_reader::{ParquetRecordBatchReader, ParquetRecordBatchReaderBuilder};
use parquet::errors::ParquetError;

use crate::LoadError;

/// Rows per chunk when a file is read in chunks.
const CHUNK_ROWS: usize = 1 << 16;


/// The columns named `columns` of the Parquet file at `path`, every row, in one batch. Columns are found by exact
/// top-level name, so a column called `a.b` is that column, not a field `b` inside `a`.
pub(crate) fn read_columns(path: &Path, columns: &[&str]) -> Result<RecordBatch, LoadError> {
    let reader = open(path, columns, None)?;
    let schema = reader.schema();

    let mut batches: Vec<RecordBatch> = reader
        .collect::<Result<_, _>>()
        .map_err(|source| arrow(path, source))?;

    // Read with the file's row count as the batch size: one batch, which needs no copying into another.
    if batches.len() == 1 {
        return Ok(batches.remove(0));
    }

    concat_batches(&schema, &batches).map_err(|source| arrow(path, source))
}


/// The same columns, `CHUNK_ROWS` rows at a time in file order, so only one chunk is in memory at once.
pub(crate) fn read_chunks(
    path: &Path,
    columns: &[&str],
    mut each: impl FnMut(RecordBatch) -> Result<(), LoadError>,
) -> Result<(), LoadError> {
    let reader = open(path, columns, Some(CHUNK_ROWS))?;

    for batch in reader {
        each(batch.map_err(|source| arrow(path, source))?)?;
    }

    Ok(())
}


/// A reader of `columns`, `batch_rows` rows at a time, or every row at once when `None`.
fn open(
    path: &Path,
    columns: &[&str],
    batch_rows: Option<usize>,
) -> Result<ParquetRecordBatchReader, LoadError> {
    let file = File::open(path).map_err(|source| LoadError::Io {
        path: path.to_path_buf(),
        source,
    })?;

    let builder =
        ParquetRecordBatchReaderBuilder::try_new(file).map_err(|source| parquet(path, source))?;
    let mut roots = Vec::with_capacity(columns.len());

    for &column in columns {
        let Some((index, _)) = builder.schema().column_with_name(column) else {
            return Err(LoadError::MissingColumn {
                path: path.to_path_buf(),
                column: column.to_string(),
            });
        };

        roots.push(index);
    }

    let rows = builder.metadata().file_metadata().num_rows() as usize;
    let projection = ProjectionMask::roots(builder.parquet_schema(), roots);

    builder
        .with_projection(projection)
        .with_batch_size(batch_rows.unwrap_or(rows.max(1)))
        .build()
        .map_err(|source| parquet(path, source))
}


fn arrow(path: &Path, source: ArrowError) -> LoadError {
    LoadError::Arrow {
        path: path.to_path_buf(),
        source,
    }
}


fn parquet(path: &Path, source: ParquetError) -> LoadError {
    LoadError::Parquet {
        path: path.to_path_buf(),
        source,
    }
}
