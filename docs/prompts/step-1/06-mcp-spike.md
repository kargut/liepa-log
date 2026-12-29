# Prompt 6: MCP spike

Step 5 builds the MCP server on `rmcp`, the official Rust SDK. Nothing in
this project has used it yet, and the protocol changed in 2026: the
2026-07-28 revision removed the session handshake. Find out with a throwaway
server what the SDK does today, and whether real clients can call a tool in
it, before anything is built on it. This prompt builds nothing in `core/` or
`app/`.

Read these first:

- `docs/prompts/step-1/README.md`: "Before you start" and the table "The MCP
  spike". Those are the choices. This prompt is the procedure.
- `docs/architecture.md`: "The MCP server" and "Allowed folders". Those are
  the claims this spike tests.

## Before you write

Do not write against the SDK from memory. It has changed often.

- Find the current stable version of `rmcp` on crates.io, and read its
  README, its feature list and its server examples in
  https://github.com/modelcontextprotocol/rust-sdk at that version.
- Read the key changes of the 2026-07-28 revision:
  https://modelcontextprotocol.io/specification/2026-07-28/changelog

## The program

`spikes/mcp-hello/`, a Cargo project of its own with its own `Cargo.toml`
and `Cargo.lock`. It is not a member of the workspace. It may be rough.

- **Transport:** stdio.
- **One tool, `version`.** It takes no input. It returns the text
  `liepa-log spike 0.0.0`, and structured content with `name` and `version`,
  with an output schema. It is marked read-only.
- **stdout carries the protocol and nothing else.** Every other line goes to
  stderr and to `target/mcp-spike.log`, at the repository root.
- **The log.** At start: the time, the working folder, the arguments, and
  the path of the program. For every request: the time, the method, the
  protocol revision it carried, and the client's name and version when the
  request has them.
- **The server ends** when stdin closes.

## Without a client

Write a script in the spike folder that starts the server, sends requests on
stdin and stores what comes back, with what was sent, in
`spikes/mcp-hello/exchange.txt`. Python is fine here. Send these:

1. **The 2026-07-28 way:** no handshake. `server/discover`, then
   `tools/list`, then `tools/call` for `version`, each with its protocol
   revision where that revision puts it.
2. **The older way:** `initialize` with revision 2025-11-25, the
   `notifications/initialized` notification, then `tools/list` and
   `tools/call`.
3. **A revision that does not exist,** such as `1999-01-01`.
4. **A call to a tool that does not exist.**
5. **`version` called with an argument** it does not have.
6. **A line that is not JSON.**
7. **stdin closed** while the server waits.

## What to find out

Answer each of these in the notes, with the evidence.

**The SDK**

- The version, the features you turned on, and what each is for.
- The Rust version it needs.
- The time of a clean release build, the size of the program, and the
  number of crates in `Cargo.lock`.
- Which async runtime it needs, and whether a tool can run blocking code on
  another thread, as the architecture's core calls will.

**The protocol**

- Which revisions the server accepts, and which it answers with.
- Does it answer the 2026-07-28 requests with no handshake? Does it answer
  the older handshake? One server for both, or a setting?
- What comes back for the revision that does not exist.
- Whether the SDK uses anything the 2026-07-28 revision deprecates: Roots,
  Sampling, Logging.

**The tool**

- The tool as `tools/list` shows it: the input schema of a tool with no
  input, the output schema, the read-only mark.
- The result as `tools/call` returns it: the text and the structured
  content.
- How the SDK returns a tool's own error, such as "file is outside the
  roots", so that the model sees the message. How that differs from a
  protocol error. What exchanges 4 and 5 returned.
- How a tool learns that its request was cancelled. Read it in the SDK and
  say what you found. Do not build it.

**The process**

- The time from start to the first answer.
- Does the process end by itself when stdin closes, with code 0?
- What a panic inside a tool does: what the client gets, and whether
  anything reaches stdout. Try it with a line of code that you take out
  again.
- Does anything but the protocol ever reach stdout?

## With clients

I add the server to each client and call the tool. Do not edit a client's
settings file yourself.

For Claude Code, and for the second client that I name, give me:

- The exact lines to add, with the full path of the built program on this
  machine. Mind the backslashes in JSON.
- What to type to make the client call the tool.
- What to look for.

After I have called the tool in a client, read `target/mcp-spike.log` and
note for that client:

- Its name and version, as it reported them.
- The protocol revision it used, and whether it sent a handshake.
- The working folder it started the server in. The architecture makes that
  folder the default root, so this decides whether that default is usable.
- What I say I saw: the text, the structured content, or both.

If I have named no second client, ask. If a client cannot be made to work,
write down what happened and go on.

## The notes

Write `docs/mcp-notes.md`, as the other documents in `docs/` are written:

- **A status line** with the date, and the versions: `rmcp`, Rust, each
  client.
- **What works,** as a short list.
- **A table of clients:** client, version, revision, handshake, working
  folder, what it showed.
- **The answers** to "What to find out", under the same four headings.
- **What step 5 should do differently** from the architecture, if anything.
- **What was not tested.**

Then bring `docs/architecture.md` in line, in "The MCP server" and "Allowed
folders" only:

- A sentence that the spike showed to be wrong is replaced, not added to.
- If a client starts the server in a folder that is useless as a root, such
  as the system folder or the client's own program folder, say so in
  "Allowed folders", and report it to me as an open decision. Do not choose
  a new default yourself.
- Change the `rmcp` version in "Dependencies" if it moved.

## Rules

- Nothing under `core/`, `app/` or `testgen/` changes, and no dependency is
  added to the workspace.
- One tool. No file reading and no analysis.
- Do not commit.

## Report back

- Where the notes are, and the table of clients.
- Each sentence you changed in the architecture, before and after.
- Anything that makes `rmcp` a risk for step 5.
- What I still have to do in a client.
