# Skykeep Notes MCP server

This optional local server exposes Apple Notes through a Skykeep library. It uses
the library and the signed-in Skykeep session. For queued writes to reach iCloud,
keep Skykeep running with Notes active.

From the repository root:

```sh
cargo build --locked -p skykeep-mcp-bridge
npm ci --prefix MCP
```

Configure a trusted MCP client to run node with the absolute path to
MCP/server.mjs as its argument. Set SKYKEEP_LIBRARY_DIR to the directory
containing your Skykeep library.db. Set SKYKEEP_MCP_BRIDGE if you built the
bridge somewhere other than the default Cargo target directory.

The server exposes tools for reading, searching, creating and editing notes,
managing folders, and working with attachments, tables, tags and dividers.
Only connect clients that should be able to read and modify your notes and attachments.
