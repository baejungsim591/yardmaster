//! "What is this?" for a row: a prompt describing the process for an assistant, a web
//! search query, and the URLs that open them.
//!
//! Nothing here talks to the network. Opening one of these URLs happens only when the
//! user clicks "Ask" or "Search", through the OS default browser, and the settings pick
//! which assistant and search engine to use. The prompt is built from the same
//! redacted snapshot the list shows, so secrets stripped by `yardmaster-core` never end up
//! in a query string, and the command line also goes through the hygiene masker.

use std::fmt::Write as _;

use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use yardmaster_core::{Assistant, BindScope, SearchEngine};

use crate::view::{human_age, PortRow};

/// Prompt describing the row, ready to paste into any assistant.
#[must_use]
pub fn prompt(row: &PortRow, now_ms: u64) -> String {
    let e = &row.entry;
    let d = &row.display;
    let mut lines = vec![
        "I'm looking at a process listening on my machine. In a few sentences: what is it, \
         is it normal to have it running on a developer machine, and how do I stop it \
         cleanly if I don't need it?"
            .to_string(),
        String::new(),
    ];

    let bound: Vec<String> = e.bind_addrs.iter().map(ToString::to_string).collect();
    let reach = if e.scope == BindScope::Network {
        " (reachable from the local network)"
    } else {
        " (this machine only)"
    };
    lines.push(format!(
        "Port: {} ({}), bound to {}{reach}",
        e.port,
        e.protocol,
        if bound.is_empty() {
            "unknown".to_string()
        } else {
            bound.join(", ")
        }
    ));
    lines.push(format!("Process: {} (pid {})", e.process_name, e.pid));
    if !e.cmdline.is_empty() {
        // The list's snapshot is already redacted; the hygiene masker also catches the
        // shapes it knows (headers, JSON keys, vendor prefixes) before the text goes
        // into a URL.
        lines.push(format!(
            "Command: {}",
            yardmaster_agents::hygiene::mask_secrets(&e.cmdline.join(" "))
        ));
    }
    if let Some(cwd) = &e.cwd {
        let gone = if e.cwd_exists {
            ""
        } else {
            " (the folder no longer exists)"
        };
        lines.push(format!("Folder: {}{gone}", cwd.display()));
    }
    if let Some(project) = &d.project {
        let mut line = format!("Project: {project}");
        if let Some(f) = &d.framework {
            let _ = write!(line, ", {f}");
        }
        if let Some(b) = &d.branch {
            let _ = write!(line, ", git branch {b}");
        }
        lines.push(line);
    }
    let started = e
        .started_at
        .filter(|_| now_ms > 0)
        .map(|s| human_age(now_ms / 1000, s));
    let by = match e.agent.as_ref() {
        Some(a) if a.session_alive == Some(false) => Some(format!(
            "by a {} session that has since ended",
            a.agent.label()
        )),
        Some(a) => Some(format!("by {}", a.agent.label())),
        None => None,
    };
    match (started, by) {
        (Some(when), Some(who)) => lines.push(format!("Started: {when}, {who}")),
        (Some(when), None) => lines.push(format!("Started: {when}")),
        (None, Some(who)) => lines.push(format!("Started {who}")),
        (None, None) => {}
    }
    lines.push(format!("Memory: {}", d.memory));
    lines.push(String::new());
    lines.push(format!("The tool that listed it says: \"{}\"", d.safety));
    lines.join("\n")
}

/// Short web search query for the row.
#[must_use]
pub fn query(row: &PortRow) -> String {
    let e = &row.entry;
    let mut q = format!("\"{}\" listening on port {}", e.process_name, e.port);
    if let Some(f) = &row.display.framework {
        q.push(' ');
        q.push_str(f);
    }
    q
}

/// Human name of an assistant.
#[must_use]
pub fn assistant_name(assistant: Assistant) -> &'static str {
    match assistant {
        Assistant::Claude => "Claude",
        Assistant::ChatGpt => "ChatGPT",
        Assistant::Perplexity => "Perplexity",
    }
}

/// Human name of a search engine.
#[must_use]
pub fn search_engine_name(engine: SearchEngine) -> &'static str {
    match engine {
        SearchEngine::DuckDuckGo => "DuckDuckGo",
        SearchEngine::Google => "Google",
        SearchEngine::Kagi => "Kagi",
    }
}

/// URL that opens the assistant with the prompt pre-filled.
#[must_use]
pub fn assistant_url(assistant: Assistant, prompt: &str) -> String {
    let q = encode(prompt);
    match assistant {
        Assistant::Claude => format!("https://claude.ai/new?q={q}"),
        Assistant::ChatGpt => format!("https://chatgpt.com/?q={q}"),
        Assistant::Perplexity => format!("https://www.perplexity.ai/search?q={q}"),
    }
}

/// URL that runs the query on the search engine.
#[must_use]
pub fn search_url(engine: SearchEngine, query: &str) -> String {
    let q = encode(query);
    match engine {
        SearchEngine::DuckDuckGo => format!("https://duckduckgo.com/?q={q}"),
        SearchEngine::Google => format!("https://www.google.com/search?q={q}"),
        SearchEngine::Kagi => format!("https://kagi.com/search?q={q}"),
    }
}

fn encode(text: &str) -> String {
    utf8_percent_encode(text, NON_ALPHANUMERIC).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view;
    use yardmaster_core::{Category, Classification, Config, PortEntry, Protocol};

    fn entry() -> PortEntry {
        PortEntry {
            port: 3000,
            protocol: Protocol::Tcp,
            bind_addrs: vec!["0.0.0.0".parse().expect("ip")],
            scope: BindScope::Network,
            pid: 4242,
            parent_pid: None,
            process_name: "node".into(),
            exe: None,
            cmdline: vec!["next-server".into(), "(v14.2.3)".into()],
            cwd: Some("/Users/me/blog".into()),
            cwd_exists: true,
            started_at: Some(1_000),
            cpu_percent: 0.0,
            memory_bytes: 92 << 20,
            user: None,
            same_user: true,
            project: None,
            agent: None,
            orphan: None,
            classification: Classification {
                category: Category::Dev,
                hidden_by_default: false,
                helper_port: false,
                protected_by_default: false,
            },
        }
    }

    #[test]
    fn prompt_lists_the_facts_and_the_safety_sentence() {
        let row = view::row(&entry(), &Config::default());
        let text = prompt(&row, (1_000 + 7200) * 1000);
        assert!(text.starts_with("I'm looking at a process"));
        assert!(
            text.contains("Port: 3000 (tcp), bound to 0.0.0.0 (reachable from the local network)")
        );
        assert!(text.contains("Process: node (pid 4242)"));
        assert!(text.contains("Command: next-server (v14.2.3)"));
        assert!(text.contains("Folder: /Users/me/blog"));
        assert!(text.contains("Started: 2 hours ago"));
        assert!(text.contains("Memory: 92 MB"));
        assert!(text.contains("The tool that listed it says: \"Dev server"));
    }

    #[test]
    fn urls_encode_the_text() {
        assert_eq!(
            assistant_url(Assistant::Claude, "a b&c"),
            "https://claude.ai/new?q=a%20b%26c"
        );
        assert_eq!(
            search_url(SearchEngine::Google, "\"node\" port 3000"),
            "https://www.google.com/search?q=%22node%22%20port%203000"
        );
        assert!(search_url(SearchEngine::Kagi, "x").starts_with("https://kagi.com/search?q="));
        assert!(assistant_url(Assistant::Perplexity, "x").contains("perplexity.ai"));
    }

    #[test]
    fn query_mentions_process_port_and_framework() {
        let row = view::row(&entry(), &Config::default());
        assert_eq!(query(&row), "\"node\" listening on port 3000");
    }
}
