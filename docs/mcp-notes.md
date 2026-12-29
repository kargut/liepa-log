# MCP notes

Status: measured on 2026-12-29 with `rmcp` 3.17.1 and Rust 1.100.1, by a
script and in two clients: Claude Code 2.1.358 and Claude Desktop
20.3155.2.0.

## The question

Step 5 of the [plan](plan.md) builds the MCP server on `rmcp`, the official
Rust SDK. The [architecture](architecture.md) chose protocol revision
2026-07-28, which removed the session handshake. What does the SDK do today,
and can real clients call a tool in a server built on it?

## The program

[`spikes/mcp-hello/`](../spikes/mcp-hello/) is a server over stdio with one
tool, `version`. It takes no input and returns the text
`liepa-log spike 0.0.0` and the structured content
`{"name": "liepa-log spike", "version": "0.0.0"}`.

- **The log:** every line that is not the protocol goes to stderr and to
  `target/mcp-spike.log`. The times in it are UTC.
- **Every request is logged from the bytes of stdin,** not from the handler.
  The SDK refuses some requests by itself, and the handler never sees those.
- **The script:** `spikes/mcp-hello/exchange.py` starts the server once for
  each exchange and sends JSON-RPC lines by hand. What it sent and what came
  back is in [`exchange.txt`](../spikes/mcp-hello/exchange.txt). The numbers
  in brackets below, such as (3a), are exchanges in that file.

## What works

- One server answers the 2026-07-28 requests with no handshake and the older
  handshake. No setting chooses between them.
- The tool is listed with an input schema, an output schema and the
  read-only mark.
- A call returns the text and the structured content, in both revisions.
- A tool's own error reaches the client as a result with the message in it.
- The process ends by itself with code 0 when stdin closes.
- A panic in a tool is answered with an error, and the server stays up.
- Nothing but the protocol reached stdout.
- A tool can run blocking code on another thread.
- The tool answered in Claude Code, the 2026-07-28 way, and in Claude
  Desktop, after the older handshake.

What does not work everywhere: the folder the process starts in as the
default root. Claude Desktop starts the server in `C:\WINDOWS\system32`, so
it needs `--root` in its settings.

## Clients

| Client | Version | Revision | Handshake | Working folder | What it showed |
|---|---|---|---|---|---|
| Claude Code | `claude-code` 2.1.358 | 2026-07-28 | No. `server/discover`, then `tools/list` | `C:\work\liepa-log`, the project folder | The structured content |
| Claude Desktop | `local-agent-mode-liepa-log-spike` 1.0.0 | 2025-11-25 | Yes | `C:\WINDOWS\system32` | The structured content |

The name and the version are what the client reported. Claude Desktop
reports a name it builds from the server's name, and 1.0.0. The app itself
is 20.3155.2.0, the version of its Windows package.

What the log of `target/mcp-spike.log` shows for each:

- **Claude Code sends everything with every request.** `_meta` carries the
  revision, the client's name, title, version, description and web address,
  and its capabilities. It asks `server/discover` first, waits for the
  answer, and then lists the tools.
- **Claude Desktop sends `initialize` with 2025-11-25,** then
  `notifications/initialized`, then `tools/list`. Its later requests carry
  no revision and no name.
- **Both declare the Roots capability,** which 2026-07-28 deprecates. Claude
  Desktop also sent `notifications/roots/list_changed` five times in 100
  seconds. The SDK took them and did nothing.
- **Both send a progress token** with `tools/call`.
- **Both keep the process running** after the call. Each process holds
  about 6.5 MB of memory.

What the model got:

- **The structured content, and not the text.** Both clients showed
  `{"name":"liepa-log spike","version":"0.0.0"}`. The text
  `liepa-log spike 0.0.0` did not appear.
- **Checked from the inside.** A Code session in the Claude desktop app
  called the tool, and the result handed to the model was that JSON and
  nothing else.

One thing about the Claude desktop app:

- **Its Code sessions use the app's own connection.** The app holds Claude
  Code and Claude Desktop. A call from a Code session inside the app arrived
  at the process that Claude Desktop had started, with 2025-11-25 and in
  `C:\WINDOWS\system32`. A process that Claude Code started from
  `.mcp.json` in the same second listed the tools and got no call.
- **The 2026-07-28 row is from a Code session opened earlier,** before the
  server was added to Claude Desktop. `.mcp.json` was its only connection.

## The SDK

- **Version:** `rmcp` 3.17.1, released on 2026-12-28, with `rmcp-macros`
  3.17.1.
- **Features:** the default features are turned off, and three are turned
  on:
  - `server`: the server side and the tool system. It brings `schemars`, for
    the schemas, and the transport over any reader and writer.
  - `macros`: `#[tool]`, `#[tool_router]` and `#[tool_handler]`.
  - `transport-io`: the stdio transport.
- **Left out:** `base64`, `chrono` and `skill-digest`, which are on by
  default. A stdio server with tools builds and runs without them.
- **Rust:** `rmcp` asks for 1.88 and edition 2024. The highest in its
  dependencies is `uuid` 1.30.0, which asks for 1.89. The machine has
  1.100.1.
- **Clean release build:** 37.1 seconds, one run, with the crates already
  downloaded.
- **Program:** 3,683,328 bytes, with Cargo's default release profile.
- **Crates:** `Cargo.lock` holds 81 packages: the spike and 80 others. 67 of
  them are built on Windows. 4 of the 81 are there only for
  `tracing-subscriber`, which prints the log.
- **Shared with the plan:** `rmcp` itself depends on `jiff` 1.1.1 and
  `tokio` 1.55.1, the versions the architecture lists.
- **Async runtime:** Tokio, and nothing else. `rmcp` depends on `tokio`
  directly and starts one task for every request with `tokio::spawn`. The
  spike uses the multi-thread runtime. The single-thread runtime was not
  tried.
- **Blocking code:** works. The `version` tool builds its answer inside
  `tokio::task::spawn_blocking`, in every call of `exchange.txt`. The body
  of an async tool must be `Send`.
- **Requests run at the same time.** Two calls sent together were answered
  out of order: the answer to request 2 came before the answer to request 1.

## The protocol

- **Revisions the server accepts:** 2024-11-05, 2025-03-26, 2025-06-18,
  2025-11-25 and 2026-07-28. That is every revision the SDK knows, and the
  list `server/discover` returns (1). A server can narrow the list by
  writing `supported_protocol_versions` itself.
- **2026-07-28 with no handshake:** answered (1). Every request carries its
  revision, the client's name and the client's capabilities in
  `params._meta`. Every result carries `"resultType": "complete"`, and
  `tools/list` also carries `"ttlMs": 0` and `"cacheScope": "public"`.
- **The older handshake:** answered (2). `initialize` with 2025-11-25 gets
  2025-11-25 back, and the results have none of the new fields.
- **One server for both.** There is no setting. The first request decides:
  `initialize` opens a session of the older kind, and a request with its own
  revision opens the new kind. `server/discover` opens nothing.
- **`initialize` never ends on 2026-07-28.** A client that asks for
  2026-07-28 in `initialize` gets 2025-11-25, the newest revision that has a
  handshake (3c).
- **A revision that does not exist, in `_meta`:** the error -32022,
  `Unsupported protocol version`, with the revision asked for and the five
  supported ones as data. The server stays up and answers the next request
  (3a).
- **A revision that does not exist, in `initialize`:** no error. The server
  answers with 2025-11-25 and goes on (3b). The older revisions define it
  so: the server names a revision it speaks, and the client decides.
- **No handshake and no `_meta`:** the error -32602, with the names of the
  missing fields (8a, 8b).
- **A 2026-07-28 request inside an older session:** answered in the new
  form (8e).
- **`ping`:** 2026-07-28 removed it. The SDK still answers a `ping` that
  comes as the first request (8c).
- **The server's name** comes back in `_meta` of `server/discover` only.
  The revision says a server should send it with every result. The SDK does
  not.

### Roots, Sampling and Logging

The SDK still has all three, and marks each with `#[deprecated]` and the
note "deprecated by SEP-2577 and will be removed in a future release". A
server uses none of them unless its own code calls them:

- **The spike declares tools and nothing else:**
  `"capabilities": {"tools": {}}`, in both revisions (1, 2).
- **On a 2026-07-28 request the SDK refuses every request from the server to
  the client.** Roots and Sampling are such requests.
- **The SDK's own log lines go to `tracing`,** not to MCP Logging. The
  program decides where they are written.

## The tool

### As `tools/list` shows it

```json
{
  "name": "version",
  "description": "Returns the name and the version of this server. Takes no input.",
  "inputSchema": { "properties": {}, "type": "object" },
  "outputSchema": {
    "$schema": "https://json-schema.org/draft/2020-12/schema",
    "properties": {
      "name": { "description": "The name of the server.", "type": "string" },
      "version": { "description": "The version of the server.", "type": "string" }
    },
    "required": ["name", "version"],
    "type": "object"
  },
  "annotations": { "readOnlyHint": true }
}
```

- **The input schema of a tool with no input** is an object with no
  properties. It does not forbid other properties.
- **The output schema** is made by `schemars` from the Rust struct. The doc
  comments of the fields become the descriptions.
- **The read-only mark** is `annotations(read_only_hint = true)` in the
  `#[tool]` attribute.
- **The list is the same in both revisions,** apart from the three new
  fields of the result.

### As `tools/call` returns it

The 2026-07-28 way (1):

```json
{
  "resultType": "complete",
  "content": [{ "type": "text", "text": "liepa-log spike 0.0.0" }],
  "structuredContent": { "name": "liepa-log spike", "version": "0.0.0" },
  "isError": false
}
```

After the older handshake the result is the same without `resultType` (2).

- **A text that is not the JSON needs three lines by hand.** A tool that
  returns `Json<T>` gets its output schema for free, but its text is a copy
  of the JSON. The spike returns a `CallToolResult`, replaces the text, and
  names the schema in the attribute:
  `output_schema = schema_for_output::<VersionInfo>()`.
- **Nothing checks the structured content against the schema.** No code in
  the SDK's tool router compares the two.

### Errors

Tried with temporary code in the tool, which is taken out again:

- **A tool's own error** is `Ok(CallToolResult::error(...))`. The client
  gets a normal result with `"isError": true` and the message as text, so
  the model reads the message:

  ```json
  {
    "content": [{ "type": "text", "text": "file is outside the roots: C:\\Windows\\win.ini" }],
    "isError": true
  }
  ```

- **A protocol error** is `Err(ErrorData::invalid_params(...))`. The client
  gets a JSON-RPC error and no result:

  ```json
  { "code": -32602, "message": "file is outside the roots" }
  ```

  The SDK's documentation says that clients show such an error as a failed
  call, and the model does not see the message.
- **A tool that does not exist (4a, 4b):** the protocol error -32602,
  `tool not found`, in both revisions.
- **`version` with an argument it does not have (5a, 5b):** the normal
  result. The argument is ignored without a word, because the tool reads no
  arguments.
- **Read in the SDK, not run:** a tool that returns `Result<T, String>`
  turns the `Err` into a result with `"isError": true`. Arguments that do
  not fit the type of `Parameters<T>` become such a result too.

### Cancellation

Read in `src/service.rs` of the SDK, not built:

- **Every request has a token.** The tool takes a
  `RequestContext<RoleServer>` argument, and its field `ct` is a
  `CancellationToken`.
- **`notifications/cancelled` cancels the token** of the request it names.
  The SDK then drops the answer of that request when it comes.
- **A client that goes away cancels it too.** When stdin closes, the SDK
  waits up to 5 seconds for the running tools to answer, and then cancels
  every token that is left.
- **The SDK does not stop the tool.** The tool has to look at the token:
  async code waits on `ct.cancelled()`, and blocking code asks
  `ct.is_cancelled()`.

## The process

- **Start to the first answer:** 10 to 13 ms in the median. The script
  measures from starting the process to reading the first line, 20 runs,
  twice. With `tools/call` the 2026-07-28 way as the first request: medians
  of 13.3 and 12.7 ms, from 10.0 to 16.7 ms. With `initialize` first:
  medians of 12.1 and 10.0 ms, from 9.5 to 12.8 ms.
- **stdin closed:** the process ended by itself with code 0 in all 20
  exchanges. That includes stdin closed before the first request (7a),
  after a 2026-07-28 request (7b) and after the handshake (7c).
- **Before the first request it is an error to the SDK.** `serve` returns
  `ConnectionClosed` when stdin closes before a session began. The spike
  treats that as a normal end.
- **A panic in a tool:** the client gets the error -32603,
  `request handler panicked`, with no detail. The server stays up, answers
  the next request and ends with code 0. Only the two error answers reached
  stdout. This is new: 3.17.1 lists "answer a request whose handler panics"
  as a fix.
- **The text of the panic goes to stderr only.** Rust's panic hook writes
  it, so it is not in the log file.
- **A panic on the blocking thread** does not reach the SDK. It comes back
  to the tool as an error of the task. The temporary code put that error's
  text in its answer, and the text of the panic went to the client with it.
- **stdout:** 34 lines came back in the 20 exchanges, and every one is a
  JSON-RPC message. The SDK has no `println!` outside its tests.
- **A line that is not JSON** gets no answer at all, and the server goes on
  (6a, 6b). The SDK logs it at the debug level.

## What step 5 should do differently

From the architecture:

- **Serve every revision the SDK knows,** not 2026-07-28 alone. The client
  chooses: Claude Code used 2026-07-28 and Claude Desktop used 2025-11-25.
  The SDK does both at no cost.
- **Keep the folder the process starts in as the default root,** and say
  what it costs. It is the project folder in Claude Code and
  `C:\WINDOWS\system32` in Claude Desktop. Decided on 2026-12-29: the
  default stays, and a Claude Desktop user passes `--root` in the `args` of
  the settings:

  ```json
  "args": ["mcp", "--root", "C:\\logs"]
  ```

- **Make the refusal say so.** "File is outside the roots" must name the
  roots and `--root`, or the Claude Desktop user sees `system32` and no way
  out. The setup text for Claude Desktop needs the `args` line too.
- **Put everything the model needs in the structured content.** Both
  clients gave the model the structured content and dropped the text. The
  short text is for clients that show only text, as the architecture says,
  and no such client was found.
- **Do not count on the client's name.** In 2026-07-28 the name is a
  "should", and Claude Desktop reports a name of its own making.

In the code:

- **Features:** `default-features = false`, with `server`, `macros` and
  `transport-io`.
- **One helper for the result of all ten tools:** it takes the struct of
  the core and the short text, and builds the `CallToolResult`. Each tool
  names its output schema in the attribute.
- **Test the structured content against the output schema.** The SDK does
  not, and the stored JSON files of the MCP test are the place for it.
- **Errors the model should read are results,** with `"isError": true`:
  a file outside the roots, no timestamps found, a bad pattern. The
  architecture's "errors say what to do next" works only this way.
- **Refuse arguments the tool does not have.** A parameter struct with
  `#[serde(deny_unknown_fields)]` turns a misspelled argument into an error
  the model reads. Without it the argument is ignored.
- **Give the token to the pass.** The architecture's flag between buffers
  is `ct.is_cancelled()`. It also covers the client that goes away.
- **Guard "one pass per file" in the server.** The SDK runs requests at the
  same time and keeps no order.
- **Set a panic hook that writes to the log,** and never put the text of a
  failed task in an answer.
- **Treat stdin closed before the first request as a normal end.**
- **Send `tracing` to stderr.** The SDK reports through it. At the debug
  level it logs every request's method.

## What was not tested

- **A tool's error in a client.** An error result holds text and no
  structured content. Whether both clients show that text to the model was
  not tried.
- **Other clients,** and Claude Desktop on macOS or Linux, where the working
  folder is another one.
- **A client that goes away.** Both clients still had the process running
  when the log was read.
- **Cancellation.** It was read in the SDK, not run.
- **A tool with input,** and input that does not fit its schema.
- **A long call:** stdin closed while a tool runs, and whether a blocking
  pass that ignores the token keeps the process alive. Tokio's documentation
  says a runtime waits for its blocking tasks when it ends.
- **The single-thread runtime.**
- **Linux,** and `stdio_pipes`, the faster stdio transport that exists only
  there.
- **Large messages.** The transport drops a line longer than 16 MB.
- **MCP over HTTP.**
- **The build time** is one run.

## To repeat it

```powershell
cd spikes\mcp-hello
cargo build --release
python exchange.py
python exchange.py --timing
```
