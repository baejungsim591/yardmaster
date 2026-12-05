# yardmaster

Mission control for the AI coding agents on your machine, from npm: the `yardmaster`
CLI and the `yardmaster-mcp` stdio MCP server, as prebuilt binaries.

```bash
npm install -g yardmaster
yardmaster list          # what is listening on local ports, and which project owns it
yardmaster --help
```

For an MCP client, the smaller [`yardmaster-mcp`](https://www.npmjs.com/package/yardmaster-mcp)
package runs the server with `npx -y yardmaster-mcp`.

## How the binary gets here

npm installs one optional dependency that matches your OS and CPU and holds the binary
built for it:

| Package | Platform |
|---|---|
| `yardmaster-darwin-arm64` | macOS, Apple silicon |
| `yardmaster-darwin-x64` | macOS, Intel |
| `yardmaster-linux-x64` | Linux x86_64, glibc 2.35 or newer |
| `yardmaster-linux-arm64` | Linux arm64, glibc 2.35 or newer |
| `yardmaster-win32-x64` | Windows x64 |

There is no postinstall script and nothing is downloaded at install time. If you
install with `--omit=optional` (or `--no-optional`), the binary is missing and the
command says so. musl-based Linux (Alpine) is not supported by these packages.

The tray app, Homebrew, and other ways to install: https://getyardmaster.app/docs

MIT licensed. No telemetry, no account.
