//! `proxima-server`: loads a graph, then serves the HTTP API until SIGTERM or Ctrl-C.
//!
//!     proxima-server --schema schema.json --data <dir> [--snapshot <name>.proxima] [--tcp 127.0.0.1:7600]
//!     proxima-server --snapshot <name>.proxima [--tcp …]
//!
//! 1. The graph: from the snapshot when one exists, else from the Parquet datasets the schema names, written to the
//!    snapshot afterwards when `--snapshot` is given.
//! 2. Serve the routes (`proxima_server::router`) on the TCP address.
//! 3. On SIGTERM or Ctrl-C, finish the requests running and exit.

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Instant;

use proxima_core::graph::Graph;
use proxima_load::{load, snapshot};
use proxima_server::{router, schema_file};
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};

const DEFAULT_TCP: &str = "127.0.0.1:7600";


/// The command line.
struct Config {
    schema: Option<PathBuf>,
    data: Option<PathBuf>,
    snapshot: Option<PathBuf>,
    tcp: String,
}


impl Config {
    fn from_args(mut args: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut config = Config {
            schema: None,
            data: None,
            snapshot: None,
            tcp: DEFAULT_TCP.to_string(),
        };

        while let Some(flag) = args.next() {
            let value = args.next().ok_or(format!("{flag} needs a value"))?;

            match flag.as_str() {
                "--schema" => config.schema = Some(value.into()),
                "--data" => config.data = Some(value.into()),
                "--snapshot" => config.snapshot = Some(value.into()),
                "--tcp" => config.tcp = value,
                other => return Err(format!("unknown argument {other}")),
            }
        }

        Ok(config)
    }
}


fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,

        Err(message) => {
            eprintln!("proxima-server: {message}");
            ExitCode::FAILURE
        }
    }
}


fn run() -> Result<(), String> {
    let config = Config::from_args(std::env::args().skip(1))?;
    let graph = graph(&config)?;

    let runtime = tokio::runtime::Runtime::new().map_err(|e| format!("tokio: {e}"))?;

    runtime.block_on(serve(&config.tcp, Arc::new(graph)))
}


/// The graph to serve: the snapshot if it exists, else the datasets (then written to the snapshot, if one is named).
fn graph(config: &Config) -> Result<Graph, String> {
    let started = Instant::now();

    if let Some(at) = &config.snapshot
        && at.exists()
    {
        let graph = snapshot::read(at).map_err(|e| format!("snapshot: {e}"))?;

        eprintln!(
            "read {} nodes from {} in {:.2} s",
            graph.node_count(),
            at.display(),
            started.elapsed().as_secs_f64()
        );

        return Ok(graph);
    }

    let (Some(schema), Some(data)) = (&config.schema, &config.data) else {
        return Err("give --schema and --data, or --snapshot of an existing snapshot".to_string());
    };

    let schema = schema_file::read(schema)?;
    let (graph, report) = load(data, &schema).map_err(|e| format!("load: {e}"))?;

    eprintln!(
        "loaded {} nodes in {:.2} s",
        graph.node_count(),
        started.elapsed().as_secs_f64()
    );

    for t in report
        .node_types
        .iter()
        .filter(|t| t.without_key + t.duplicate_keys > 0)
    {
        eprintln!(
            "  {}: {} rows without a key, {} repeated keys",
            t.name, t.without_key, t.duplicate_keys
        );
    }

    for l in report
        .link_types
        .iter()
        .filter(|l| l.empty + l.dangling > 0)
    {
        eprintln!(
            "  {}: {} with an empty key, {} pointing to no node",
            l.name, l.empty, l.dangling
        );
    }

    if let Some(at) = &config.snapshot {
        snapshot::write(&graph, at).map_err(|e| format!("snapshot: {e}"))?;
        eprintln!("wrote the snapshot {}", at.display());
    }

    Ok(graph)
}


async fn serve(address: &str, graph: Arc<Graph>) -> Result<(), String> {
    let listener = TcpListener::bind(address)
        .await
        .map_err(|e| format!("{address}: {e}"))?;

    eprintln!("listening on http://{address}");

    axum::serve(listener, router(graph))
        .with_graceful_shutdown(stopped())
        .await
        .map_err(|e| format!("serve: {e}"))?;

    eprintln!("stopped");

    Ok(())
}


/// Resolves on SIGTERM (`docker stop`, Kubernetes) or Ctrl-C.
async fn stopped() {
    let mut terminate = signal(SignalKind::terminate()).expect("SIGTERM can be listened for");

    tokio::select! {
        _ = terminate.recv() => {}
        _ = tokio::signal::ctrl_c() => {}
    }
}
