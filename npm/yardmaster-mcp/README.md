# yardmaster-mcp

Yardmaster's stdio MCP server for AI coding agents. It tells an agent what is
listening on local ports and who started it (project, framework, git branch, agent
session), picks free ports, stops leftovers safely, and reads agent usage, config, and
history from the files the agents keep on disk.

```bash
claude mcp add yardmaster -- npx -y yardmaster-mcp
codex mcp add yardmaster -- npx -y yardmaster-mcp
```

Or in any client's JSON config:

```json
{
  "mcpServers": {
    "yardmaster": { "command": "npx", "args": ["-y", "yardmaster-mcp"] }
  }
}
```

`npx -y yardmaster-mcp --version` prints the version and exits.

This package depends on [`yardmaster`](https://www.npmjs.com/package/yardmaster),
which brings the prebuilt binary for your platform (macOS arm64/x64, Linux x64/arm64
with glibc 2.35 or newer, Windows x64). No postinstall script, nothing downloaded at
install time.

Docs and the tool reference: https://getyardmaster.app/docs

MIT licensed. No telemetry, no account.
