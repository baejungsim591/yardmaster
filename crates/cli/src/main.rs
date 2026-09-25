//! `portkit` command line interface.

use anyhow::Context;
use clap::{Parser, Subcommand};
use comfy_table::{presets::UTF8_FULL_CONDENSED, Cell, ContentArrangement, Table};
use portkit_core::{PortEntry, Snapshot};

#[derive(Parser)]
#[command(
    name = "portkit",
    version,
    about = "See what is listening on your local ports"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// List listening ports (default when no subcommand is given)
    List {
        /// Emit JSON instead of a table
        #[arg(long)]
        json: bool,
        /// Include UDP sockets as well as TCP listeners
        #[arg(long)]
        udp: bool,
    },
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    match cli.command.unwrap_or(Command::List {
        json: false,
        udp: false,
    }) {
        Command::List { json, udp } => list(json, udp),
    }
}

fn list(json: bool, include_udp: bool) -> anyhow::Result<()> {
    let mut snapshot = portkit_core::snapshot().context("could not read listening sockets")?;
    if !include_udp {
        snapshot
            .entries
            .retain(|e| e.protocol == portkit_core::Protocol::Tcp);
    }

    if json {
        println!("{}", serde_json::to_string_pretty(&snapshot)?);
    } else {
        println!("{}", render_table(&snapshot));
    }
    Ok(())
}

fn render_table(snapshot: &Snapshot) -> Table {
    let mut table = Table::new();
    table
        .load_preset(UTF8_FULL_CONDENSED)
        .set_content_arrangement(ContentArrangement::Dynamic)
        .set_header(["PORT", "PROTO", "SCOPE", "PID", "PROCESS", "MEM", "CWD"]);

    for entry in &snapshot.entries {
        table.add_row(row(entry));
    }
    table
}

fn row(entry: &PortEntry) -> Vec<Cell> {
    vec![
        Cell::new(entry.port),
        Cell::new(entry.protocol),
        Cell::new(match entry.scope {
            portkit_core::BindScope::Loopback => "local",
            portkit_core::BindScope::Network => "LAN",
        }),
        Cell::new(entry.pid),
        Cell::new(&entry.process_name),
        Cell::new(human_bytes(entry.memory_bytes)),
        Cell::new(
            entry
                .cwd
                .as_deref()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
        ),
    ]
}

#[allow(clippy::cast_precision_loss)]
fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::human_bytes;

    #[test]
    fn formats_bytes() {
        assert_eq!(human_bytes(512), "512 B");
        assert_eq!(human_bytes(1536), "1.5 KB");
        assert_eq!(human_bytes(5 * 1024 * 1024), "5.0 MB");
    }
}
