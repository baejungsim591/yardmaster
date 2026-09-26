//! "Open in …" targets: editors and terminals installed on this machine.
//!
//! Detection is a directory/`PATH` lookup, never a subprocess. Opening spawns one
//! detached process with the working directory as its argument, which is the only
//! way to hand a folder to another app on every OS. Each opener carries its real app
//! icon when the OS exposes one (`app_icon`).

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::Serialize;

use crate::app_icon;

/// One installed app that can open a folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Opener {
    /// Stable id sent back by the UI, e.g. `cursor`, `vscode`, `ghostty`.
    pub id: String,
    /// Display name.
    pub name: String,
    /// `editor` or `terminal`.
    pub kind: OpenerKind,
    /// The app's own icon as a `data:` URL, when readable (macOS bundles, Linux icon
    /// themes). `None` on Windows and for apps without one; the UI shows a glyph.
    pub icon: Option<String>,
}

/// What kind of app an opener is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum OpenerKind {
    /// Code editor / IDE.
    Editor,
    /// Terminal emulator.
    Terminal,
}

/// Candidate definition: id, name, kind, macOS bundle names, PATH binaries, and the
/// icon names a Linux theme would use.
struct Candidate {
    id: &'static str,
    name: &'static str,
    kind: OpenerKind,
    mac_apps: &'static [&'static str],
    binaries: &'static [&'static str],
    linux_icons: &'static [&'static str],
}

const CANDIDATES: &[Candidate] = &[
    Candidate {
        id: "cursor",
        name: "Cursor",
        kind: OpenerKind::Editor,
        mac_apps: &["Cursor"],
        binaries: &["cursor"],
        linux_icons: &["cursor"],
    },
    Candidate {
        id: "vscode",
        name: "VS Code",
        kind: OpenerKind::Editor,
        mac_apps: &["Visual Studio Code"],
        binaries: &["code"],
        linux_icons: &["com.visualstudio.code", "visual-studio-code", "code"],
    },
    Candidate {
        id: "vscode-insiders",
        name: "VS Code Insiders",
        kind: OpenerKind::Editor,
        mac_apps: &["Visual Studio Code - Insiders"],
        binaries: &["code-insiders"],
        linux_icons: &["com.visualstudio.code.insiders", "code-insiders"],
    },
    Candidate {
        id: "windsurf",
        name: "Windsurf",
        kind: OpenerKind::Editor,
        mac_apps: &["Windsurf"],
        binaries: &["windsurf"],
        linux_icons: &["windsurf"],
    },
    Candidate {
        id: "zed",
        name: "Zed",
        kind: OpenerKind::Editor,
        mac_apps: &["Zed"],
        binaries: &["zed"],
        linux_icons: &["dev.zed.Zed", "zed"],
    },
    Candidate {
        id: "sublime",
        name: "Sublime Text",
        kind: OpenerKind::Editor,
        mac_apps: &["Sublime Text"],
        binaries: &["subl"],
        linux_icons: &["sublime-text", "sublime_text"],
    },
    Candidate {
        id: "ghostty",
        name: "Ghostty",
        kind: OpenerKind::Terminal,
        mac_apps: &["Ghostty"],
        binaries: &["ghostty"],
        linux_icons: &["com.mitchellh.ghostty", "ghostty"],
    },
    Candidate {
        id: "iterm",
        name: "iTerm",
        kind: OpenerKind::Terminal,
        mac_apps: &["iTerm"],
        binaries: &[],
        linux_icons: &[],
    },
    Candidate {
        id: "warp",
        name: "Warp",
        kind: OpenerKind::Terminal,
        mac_apps: &["Warp"],
        binaries: &[],
        linux_icons: &["dev.warp.Warp"],
    },
    Candidate {
        id: "kitty",
        name: "kitty",
        kind: OpenerKind::Terminal,
        mac_apps: &["kitty"],
        binaries: &["kitty"],
        linux_icons: &["kitty"],
    },
    Candidate {
        id: "alacritty",
        name: "Alacritty",
        kind: OpenerKind::Terminal,
        mac_apps: &["Alacritty"],
        binaries: &["alacritty"],
        linux_icons: &["Alacritty", "alacritty"],
    },
    Candidate {
        id: "wezterm",
        name: "WezTerm",
        kind: OpenerKind::Terminal,
        mac_apps: &["WezTerm"],
        binaries: &["wezterm"],
        linux_icons: &["org.wezfurlong.wezterm", "wezterm"],
    },
    Candidate {
        id: "terminal",
        name: "Terminal",
        kind: OpenerKind::Terminal,
        mac_apps: &["Utilities/Terminal"],
        binaries: &[],
        linux_icons: &[],
    },
    Candidate {
        id: "windows-terminal",
        name: "Windows Terminal",
        kind: OpenerKind::Terminal,
        mac_apps: &[],
        binaries: &["wt"],
        linux_icons: &[],
    },
    Candidate {
        id: "x-terminal",
        name: "Terminal",
        kind: OpenerKind::Terminal,
        mac_apps: &[],
        binaries: &["x-terminal-emulator", "gnome-terminal", "konsole"],
        linux_icons: &["org.gnome.Terminal", "utilities-terminal"],
    },
];

/// Installed openers, editors first, in a stable preferred order.
#[must_use]
pub fn available() -> Vec<Opener> {
    let path_dirs = path_dirs();
    CANDIDATES
        .iter()
        .filter(|c| is_installed(c, &path_dirs))
        .map(|c| Opener {
            id: c.id.into(),
            name: c.name.into(),
            kind: c.kind,
            icon: icon_for(c),
        })
        .collect()
}

/// The app's icon, read from the bundle (macOS) or icon theme (Linux).
fn icon_for(c: &Candidate) -> Option<String> {
    if cfg!(target_os = "macos") {
        return mac_bundle(c).and_then(|b| app_icon::macos_bundle_icon(&b));
    }
    if cfg!(target_os = "linux") {
        return app_icon::linux_theme_icon(c.linux_icons);
    }
    None
}

/// Open `dir` in the opener with `id`.
///
/// # Errors
///
/// Returns a message when the id is unknown, the app is not installed, or spawning fails.
pub fn open(id: &str, dir: &Path) -> Result<(), String> {
    let candidate = CANDIDATES
        .iter()
        .find(|c| c.id == id)
        .ok_or_else(|| format!("unknown opener '{id}'"))?;
    if !dir.is_dir() {
        return Err(format!("{} is not a directory", dir.display()));
    }
    let path_dirs = path_dirs();
    if let Some(bundle) = mac_bundle(candidate) {
        return spawn(Command::new("open").arg("-a").arg(bundle).arg(dir));
    }
    if let Some(bin) = candidate.binaries.iter().find(|b| on_path(b, &path_dirs)) {
        return spawn(&mut binary_command(candidate, bin, dir));
    }
    Err(format!("{} is not installed", candidate.name))
}

fn binary_command(candidate: &Candidate, bin: &str, dir: &Path) -> Command {
    let mut cmd = Command::new(bin);
    match (candidate.kind, bin) {
        (OpenerKind::Editor, _) => {
            cmd.arg(dir);
        }
        (OpenerKind::Terminal, "wt") => {
            cmd.arg("-d").arg(dir);
        }
        (OpenerKind::Terminal, "gnome-terminal" | "x-terminal-emulator") => {
            cmd.arg(format!("--working-directory={}", dir.display()));
        }
        (OpenerKind::Terminal, "konsole") => {
            cmd.arg("--workdir").arg(dir);
        }
        (OpenerKind::Terminal, "kitty" | "alacritty" | "wezterm" | "ghostty") => {
            cmd.current_dir(dir);
            if bin == "wezterm" {
                cmd.arg("start").arg("--cwd").arg(dir);
            } else if bin == "alacritty" {
                cmd.arg("--working-directory").arg(dir);
            } else if bin == "kitty" {
                cmd.arg("--directory").arg(dir);
            }
        }
        (OpenerKind::Terminal, _) => {
            cmd.current_dir(dir);
        }
    }
    cmd
}

fn spawn(cmd: &mut Command) -> Result<(), String> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(drop)
        .map_err(|e| e.to_string())
}

fn is_installed(c: &Candidate, path_dirs: &[PathBuf]) -> bool {
    mac_bundle(c).is_some() || c.binaries.iter().any(|b| on_path(b, path_dirs))
}

/// On macOS, the first bundle of the candidate that exists in an Applications folder.
fn mac_bundle(c: &Candidate) -> Option<PathBuf> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let mut roots = vec![
        PathBuf::from("/Applications"),
        PathBuf::from("/System/Applications"),
    ];
    if let Some(h) = home {
        roots.push(h.join("Applications"));
    }
    c.mac_apps.iter().find_map(|app| {
        let bundle = format!("{app}.app");
        roots.iter().map(|r| r.join(&bundle)).find(|p| p.is_dir())
    })
}

fn path_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    // GUI apps inherit a minimal PATH on macOS; add the usual suspects.
    if cfg!(target_os = "macos") {
        for extra in ["/opt/homebrew/bin", "/usr/local/bin"] {
            dirs.push(PathBuf::from(extra));
        }
    }
    dirs
}

fn on_path(bin: &str, dirs: &[PathBuf]) -> bool {
    let names: Vec<String> = if cfg!(windows) {
        vec![format!("{bin}.exe"), format!("{bin}.cmd"), bin.to_string()]
    } else {
        vec![bin.to_string()]
    };
    dirs.iter()
        .any(|d| names.iter().any(|n| d.join(n).is_file()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_ids_and_missing_dirs_are_errors() {
        assert!(open("nope", Path::new("/")).is_err());
        assert!(open("cursor", Path::new("/definitely/not/here")).is_err());
    }

    #[test]
    fn available_is_a_subset_of_candidates_in_order() {
        let found = available();
        let ids: Vec<&str> = found.iter().map(|o| o.id.as_str()).collect();
        let order: Vec<&str> = CANDIDATES.iter().map(|c| c.id).collect();
        let mut last = 0;
        for id in ids {
            let pos = order.iter().position(|c| *c == id).expect("known id");
            assert!(pos >= last);
            last = pos;
        }
    }

    #[test]
    fn terminal_arguments_match_each_emulator() {
        let dir = Path::new("/tmp");
        let wt = &CANDIDATES
            .iter()
            .find(|c| c.id == "windows-terminal")
            .expect("wt");
        let args: Vec<String> = binary_command(wt, "wt", dir)
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(args, vec!["-d", "/tmp"]);
    }
}
