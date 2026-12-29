//! A throwaway MCP server with one tool, `version`.
//!
//! It answers two questions before step 5 builds the real server: what does
//! the `rmcp` SDK do today, and can real clients call a tool in it? The
//! answers are in `docs/mcp-notes.md`.
//!
//! stdout carries the protocol and nothing else. Every other line goes to
//! stderr and to `target/mcp-spike.log` at the repository root.

use std::{
    fs::{File, OpenOptions},
    io::{self, Write},
    path::PathBuf,
    pin::Pin,
    sync::{Mutex, OnceLock},
    task::{Context, Poll},
    time::Instant,
};

use rmcp::{
    ErrorData as McpError, RoleServer, ServerHandler, ServiceExt,
    handler::server::tool::schema_for_output,
    model::{CallToolResult, ContentBlock},
    service::{RequestContext, ServerInitializeError},
    tool, tool_handler, tool_router,
};
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;
use tokio::io::{AsyncRead, ReadBuf};
use tracing_subscriber::fmt::MakeWriter;

const NAME: &str = "liepa-log spike";
const VERSION: &str = "0.0.0";

/// The log file. The program can be started in any folder, so the path comes
/// from where the source was built, not from the working folder.
const LOG_FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/mcp-spike.log");

const PROTOCOL_VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const CLIENT_INFO_KEY: &str = "io.modelcontextprotocol/clientInfo";

// ---------------------------------------------------------------------------
// The log: stderr and the file, never stdout
// ---------------------------------------------------------------------------

static LOG: OnceLock<Mutex<Option<File>>> = OnceLock::new();

fn open_log() {
    let path = PathBuf::from(LOG_FILE);
    if let Some(folder) = path.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    let file = OpenOptions::new().create(true).append(true).open(&path);
    if let Err(error) = &file {
        eprintln!("mcp-hello: cannot open {}: {error}", path.display());
    }
    let _ = LOG.set(Mutex::new(file.ok()));
}

/// One writer for `tracing`: every line goes to stderr and to the log file.
#[derive(Clone, Copy)]
struct Tee;

impl Write for Tee {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let _ = io::stderr().write_all(buf);
        if let Some(log) = LOG.get()
            && let Ok(mut file) = log.lock()
            && let Some(file) = file.as_mut()
        {
            let _ = file.write_all(buf);
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for Tee {
    type Writer = Tee;

    fn make_writer(&'a self) -> Self::Writer {
        Tee
    }
}

// ---------------------------------------------------------------------------
// stdin, watched: the SDK reads the same bytes, and every line is logged
// ---------------------------------------------------------------------------

/// The real stdin, with every complete line also handed to [`log_incoming`].
///
/// The SDK never shows a request that it refuses itself, such as one with a
/// revision it does not know, to the handler. Watching the bytes is the only
/// place that sees every request.
struct WatchedStdin {
    inner: tokio::io::Stdin,
    pending: Vec<u8>,
    closed: bool,
}

impl AsyncRead for WatchedStdin {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        let poll = Pin::new(&mut self.inner).poll_read(cx, buf);
        if let Poll::Ready(Ok(())) = &poll {
            let new = &buf.filled()[before..];
            if new.is_empty() {
                if !self.closed {
                    self.closed = true;
                    tracing::info!("stdin closed");
                }
            } else {
                self.pending.extend_from_slice(new);
                while let Some(end) = self.pending.iter().position(|&byte| byte == b'\n') {
                    let line: Vec<u8> = self.pending.drain(..=end).collect();
                    log_incoming(&line);
                }
            }
        }
        poll
    }
}

/// Logs one line from the client: the method, the protocol revision it
/// carried and where, and the client's name and version when it has them.
fn log_incoming(line: &[u8]) {
    let text = String::from_utf8_lossy(line);
    let text = text.trim();
    if text.is_empty() {
        return;
    }
    let Ok(message) = serde_json::from_str::<Value>(text) else {
        tracing::info!(bytes = line.len(), text = %cut(text, 200), "received a line that is not JSON");
        return;
    };
    let Some(method) = message.get("method").and_then(Value::as_str) else {
        tracing::info!(raw = %cut(text, 2000), "received a message without a method");
        return;
    };
    let kind = if message.get("id").is_some() {
        "request"
    } else {
        "notification"
    };
    let params = message.get("params");
    let meta = params.and_then(|params| params.get("_meta"));

    // 2026-07-28 puts the revision in `_meta` of every request. The older
    // revisions put it in the parameters of `initialize` and nowhere else.
    let (revision, revision_in) = match (
        meta.and_then(|meta| meta.get(PROTOCOL_VERSION_KEY))
            .and_then(Value::as_str),
        params
            .and_then(|params| params.get("protocolVersion"))
            .and_then(Value::as_str),
    ) {
        (Some(revision), _) => (revision, "_meta"),
        (None, Some(revision)) => (revision, "params"),
        (None, None) => ("-", "-"),
    };
    let client = meta
        .and_then(|meta| meta.get(CLIENT_INFO_KEY))
        .or_else(|| params.and_then(|params| params.get("clientInfo")));
    let client_name = client
        .and_then(|c| c.get("name"))
        .and_then(Value::as_str)
        .unwrap_or("-");
    let client_version = client
        .and_then(|c| c.get("version"))
        .and_then(Value::as_str)
        .unwrap_or("-");

    tracing::info!(
        kind,
        method,
        revision,
        revision_in,
        client_name,
        client_version,
        "received"
    );
    tracing::debug!(raw = %cut(text, 2000), "received, as sent");
}

fn cut(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        text.to_string()
    } else {
        let head: String = text.chars().take(limit).collect();
        format!("{head}… ({} bytes in all)", text.len())
    }
}

// ---------------------------------------------------------------------------
// The server and its one tool
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize, JsonSchema)]
struct VersionInfo {
    /// The name of the server.
    name: String,
    /// The version of the server.
    version: String,
}

#[derive(Clone)]
struct Hello;

#[tool_router]
impl Hello {
    /// The one tool. It takes no input, so it has no `Parameters<T>` argument.
    /// `RequestContext` is not an input: the SDK fills it in.
    #[tool(
        description = "Returns the name and the version of this server. Takes no input.",
        annotations(read_only_hint = true),
        output_schema = schema_for_output::<VersionInfo>()
    )]
    async fn version(
        &self,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResult, McpError> {
        // What the SDK itself knows about this request. For a client that
        // sent a handshake, both values come from the handshake.
        let revision = context
            .protocol_version()
            .map(|revision| revision.to_string());
        let client = context
            .client_info()
            .map(|client| format!("{} {}", client.name, client.version));
        tracing::info!(
            revision = revision.as_deref().unwrap_or("-"),
            client = client.as_deref().unwrap_or("-"),
            "tool `version` called, as the SDK sees it"
        );

        // The core of liepa-log is synchronous, and step 5 will call it on a
        // blocking thread. This is the same call with nothing in it.
        let info = tokio::task::spawn_blocking(|| VersionInfo {
            name: NAME.to_string(),
            version: VERSION.to_string(),
        })
        .await
        .map_err(|error| {
            McpError::internal_error(format!("blocking task failed: {error}"), None)
        })?;

        let structured = serde_json::to_value(&info).map_err(|error| {
            McpError::internal_error(format!("cannot serialize: {error}"), None)
        })?;
        // `structured` also writes the JSON as the text. The text asked for
        // here is a sentence for people, so it replaces that.
        let mut result = CallToolResult::structured(structured);
        result.content = vec![ContentBlock::text(format!("{NAME} {VERSION}"))];
        Ok(result)
    }
}

/// `#[tool_handler]` writes `list_tools`, `call_tool` and `get_info`. The
/// supported revisions are the SDK's default: all it knows.
#[tool_handler(name = "liepa-log-spike", version = "0.0.0")]
impl ServerHandler for Hello {}

#[tokio::main]
async fn main() {
    let started = Instant::now();
    open_log();
    tracing_subscriber::fmt()
        .with_writer(Tee)
        .with_ansi(false)
        .with_max_level(tracing::Level::DEBUG)
        .init();

    let working_folder = std::env::current_dir().map(|path| path.display().to_string());
    let program = std::env::current_exe().map(|path| path.display().to_string());
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    tracing::info!(
        working_folder = working_folder.as_deref().unwrap_or("?"),
        program = program.as_deref().unwrap_or("?"),
        arguments = ?arguments,
        pid = std::process::id(),
        "mcp-hello started"
    );

    // The same two handles as `rmcp::transport::stdio()`, with stdin watched.
    let stdin = WatchedStdin {
        inner: tokio::io::stdin(),
        pending: Vec::new(),
        closed: false,
    };
    let transport = (stdin, tokio::io::stdout());

    // `serve` returns after the first request that opens a session: an
    // `initialize`, or any request that carries its own revision.
    let service = match Hello.serve(transport).await {
        Ok(service) => service,
        Err(ServerInitializeError::ConnectionClosed(context)) => {
            tracing::info!(%context, ms = started.elapsed().as_millis(), "stdin closed before a session began; ending");
            return;
        }
        Err(error) => {
            tracing::error!(%error, "serving failed");
            std::process::exit(1);
        }
    };
    tracing::info!(ms = started.elapsed().as_millis(), "session began");

    match service.waiting().await {
        Ok(reason) => tracing::info!(
            ?reason,
            ms = started.elapsed().as_millis(),
            "mcp-hello ends"
        ),
        Err(error) => {
            tracing::error!(%error, "the service task failed");
            std::process::exit(1);
        }
    }
}
