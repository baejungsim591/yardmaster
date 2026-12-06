# Third-party notices

Yardmaster adapts ideas, lookup tables, and patterns from the open-source projects below.
Each place that uses one names its source in a code comment. No project's code was copied
wholesale; this file carries the copyright and license notices those projects ask for.

Libraries Yardmaster links against are listed in `Cargo.lock` and `pnpm-lock.yaml`,
each with its own license.

## MIT-licensed projects

| Project | Copyright | Used in |
|---|---|---|
| [CodexBar](https://github.com/steipete/CodexBar) | Copyright (c) 2026 Peter Steinberger | Plan-limit sources for Claude Code, Codex, Cursor, and Gemini; usage pace (`crates/agents/src/claude_limits/`, `cursor_limits.rs`, `cursor_usage.rs`, `codex_resets.rs`, `gemini_agy.rs`, `crates/core/src/config.rs`, `app/src-tauri/src/claude_fetch.rs`, `app/src-tauri/src/usage_view.rs`) |
| [portman](https://github.com/iannuttall/portman) | Copyright (c) 2026 Ian Nuttall | Process classification, project and framework detection, git inspection, agent ancestry, protected names (`crates/core/src/classify.rs`, `project/`, `agent.rs`, `kill.rs`) |
| [PortNanny](https://github.com/mukes555/PortNanny) | Copyright (c) 2024 PortNanny Contributors | Process classification, framework detection, agent signatures, command-line redaction, safe stop (`crates/core/src/classify.rs`, `project/framework.rs`, `agent.rs`, `redact.rs`, `kill.rs`) |
| [ports](https://github.com/chrisstampar/ports) | Copyright (c) 2026 Ports Christopher Stampar | Excluded system ports, project resolution (`crates/core/src/classify.rs`, `project/mod.rs`) |
| [What The Port](https://github.com/tomjohndesign/what-the-port) | Copyright (c) 2026 Tomjohn Design LLC | Project resolution, framework detection, worktree handling, agent detection (`crates/core/src/project/`, `agent.rs`, `classify.rs`) |
| [PortPilot](https://github.com/m4cd4r4/PortPilot) | Copyright (c) 2025 Macdara | Framework detection (`crates/core/src/project/framework.rs`) |
| [runhq](https://github.com/erdembas/runhq) | Copyright (c) 2026 Erdem Baş | Project detection, verify-after-stop (`crates/core/src/project/mod.rs`, `kill.rs`) |
| [portiye](https://github.com/mustafasavul/portiye) | Copyright (c) 2026 Mustafa Savul | Stop ordering, protected names (`crates/core/src/kill.rs`) |
| [fkill](https://github.com/sindresorhus/fkill) | Copyright (c) Sindre Sorhus | Stop backoff (`crates/core/src/kill.rs`) |
| [kondo](https://github.com/tbillington/kondo) | Copyright (c) 2020 Trent Billington | Project build-output types (`crates/space/src/projects.rs`) |
| [am-i-vibing](https://github.com/ascorbic/am-i-vibing) | MIT, as declared in the package's `package.json` (the repository has no LICENSE file) | Agent environment signals (`crates/core/src/agent.rs`) |

The MIT License, which applies to each project above:

```
Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Apache-2.0-licensed projects

| Project | Used in |
|---|---|
| [portless](https://github.com/vercel-labs/portless) | Workspace and worktree detection (`crates/core/src/project/mod.rs`, `project/git.rs`) |
| [gemini-cli](https://github.com/google-gemini/gemini-cli) | Session file layout, read only (`crates/agents/src/gemini.rs`) |
| [qwen-code](https://github.com/QwenLM/qwen-code) | Session file layout, read only (`crates/agents/src/qwen.rs`) |

These are used under the [Apache License, Version 2.0](https://www.apache.org/licenses/LICENSE-2.0).
None of them ships a NOTICE file. Yardmaster changed what it adapted: it reimplemented
the logic in Rust.
