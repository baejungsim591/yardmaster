//! Infer which project a process belongs to from its working directory.
//!
//! One bounded walk up from the working directory checks every known manifest per
//! directory (so a Rust service inside a JS monorepo is not mislabelled), records the
//! first `.git`, and keeps going to find a monorepo workspace root so packages get a
//! `repo/package` title instead of colliding on `web` or `app`. Heuristics adapted from
//! WhatThePort `ProjectResolver.swift` (MIT-claimed), chrisstampar/ports
//! `ProjectResolver.swift` (MIT), portman `ProjectDetector.swift` (MIT), portless
//! `auto.ts`/`workspace.ts` (Apache-2.0), and runhq `overview/runtime.rs` (MIT).

pub mod framework;
pub mod git;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use self::framework::FrameworkTag;
use self::git::GitInfo;

/// Maximum directory levels walked upwards from the start directory.
pub const MAX_WALK_DEPTH: usize = 8;

/// Language / ecosystem of a project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum ProjectKind {
    Node,
    Rust,
    Go,
    Python,
    Ruby,
    Php,
    DotNet,
    Java,
    Elixir,
    Unknown,
}

/// Where the display name came from (portless keeps a `source` next to the name so
/// mistakes are debuggable).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[allow(missing_docs)]
pub enum NameSource {
    Manifest,
    GitRoot,
    Directory,
    ProcessName,
}

/// Which manifest file was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[allow(missing_docs)]
pub enum ManifestKind {
    PackageJson,
    CargoToml,
    GoMod,
    PyProject,
    RequirementsTxt,
    ComposerJson,
    Gemfile,
    MixExs,
    DotnetProject,
    Maven,
    Gradle,
}

impl ManifestKind {
    fn project_kind(self) -> ProjectKind {
        match self {
            Self::PackageJson => ProjectKind::Node,
            Self::CargoToml => ProjectKind::Rust,
            Self::GoMod => ProjectKind::Go,
            Self::PyProject | Self::RequirementsTxt => ProjectKind::Python,
            Self::ComposerJson => ProjectKind::Php,
            Self::Gemfile => ProjectKind::Ruby,
            Self::MixExs => ProjectKind::Elixir,
            Self::DotnetProject => ProjectKind::DotNet,
            Self::Maven | Self::Gradle => ProjectKind::Java,
        }
    }
}

/// A parsed project manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    /// Path of the manifest file.
    pub path: PathBuf,
    /// Kind of manifest.
    pub kind: ManifestKind,
    /// Declared name, when the format has one.
    pub name: Option<String>,
    /// Dependency name → version string (empty when unknown). Only names that matter
    /// for framework detection are guaranteed to be present for non-JSON formats.
    pub deps: BTreeMap<String, String>,
    /// The file declares a workspace (monorepo root) rather than, or as well as, a package.
    pub workspace_root: bool,
}

/// Monorepo context for a package.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workspace {
    /// Workspace root directory.
    pub root: PathBuf,
    /// Basename of the root (the repo name in practice).
    pub root_name: String,
    /// Label of the package inside the workspace.
    pub package_label: String,
}

/// Everything inferred about the project a process belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectInfo {
    /// Display name, never empty. `repo/package` inside a monorepo.
    pub name: String,
    /// Where `name` came from.
    pub name_source: NameSource,
    /// Directory of the winning manifest, else the git root, else the start directory.
    pub root: PathBuf,
    /// Manifest that identified the project, when any.
    pub manifest: Option<Manifest>,
    /// Ecosystem.
    pub kind: ProjectKind,
    /// Framework in use, when recognisable.
    pub framework: Option<FrameworkTag>,
    /// Git facts, when the project is inside a repository.
    pub git: Option<GitInfo>,
    /// Monorepo context, when the manifest sits inside a workspace.
    pub workspace: Option<Workspace>,
}

/// Inputs for [`infer`]; borrowed so callers can pass process-table facts directly.
#[derive(Debug, Clone, Copy, Default)]
pub struct ProjectInput<'a> {
    /// Working directory of the listener.
    pub cwd: Option<&'a Path>,
    /// Executable path of the listener.
    pub exe: Option<&'a Path>,
    /// Working directory of the parent process (fallback when `cwd` is `/`).
    pub parent_cwd: Option<&'a Path>,
    /// Listener command line.
    pub cmdline: &'a [String],
    /// Parent command line (`next-server` rewrites its own argv; the parent still has it).
    pub parent_cmdline: &'a [String],
    /// Kernel process name.
    pub process_name: &'a str,
    /// Home directory; the walk stops below it.
    pub home: Option<&'a Path>,
}

/// Directories that never name a project (every app that skipped this produced nonsense
/// titles such as nine Docker ports called "Data").
const THROWAWAY_PREFIXES: &[&str] = &[
    "/tmp",
    "/var/tmp",
    "/run",
    "/snap",
    "/private/tmp",
    "/var/folders",
    "/private/var/folders",
    "/Library",
    "/System",
    "/usr",
    "/Applications",
    "/opt/homebrew",
    "/nix/store",
    "C:\\Windows",
    "C:\\Program Files",
    "C:\\Program Files (x86)",
    "C:\\ProgramData",
];

/// Folders under the home directory that never hold a project: `Library` on macOS,
/// `AppData` (which holds `%TEMP%`, `%LOCALAPPDATA%`, `%APPDATA%`) on Windows.
const HOME_THROWAWAY: &[&str] = &["Library", "AppData"];

/// `path` starts with `prefix`, comparing components without regard to case when `fold`
/// is set (Windows paths are case-insensitive: `c:\windows` is `C:\Windows`).
fn starts_with_fold(path: &Path, prefix: &Path, fold: bool) -> bool {
    if !fold {
        return path.starts_with(prefix);
    }
    let lower = |c: std::path::Component<'_>| c.as_os_str().to_string_lossy().to_lowercase();
    let mut have = path.components().map(lower);
    prefix
        .components()
        .map(lower)
        .all(|want| have.next() == Some(want))
}

/// Directory basenames that must not become a project name.
const IGNORED_BASENAMES: &[&str] = &[
    "_build",
    "build",
    "tmp",
    "dist",
    "deps",
    "target",
    "debug",
    "release",
    "node_modules",
    "bin",
    "src",
    ".venv",
    "venv",
];

/// Structural monorepo directories dropped when computing labels.
const STRUCTURAL_DIRS: &[&str] = &[
    "apps",
    "packages",
    "services",
    "libs",
    "src",
    "workspaces",
    "crates",
];

/// Infer the project for a process. Returns `None` when no usable directory exists.
#[must_use]
pub fn infer(input: &ProjectInput<'_>) -> Option<ProjectInfo> {
    let start = choose_start_dir(input)?;
    let preferred = preferred_kind(input);
    let walk = walk(&start, input.home, preferred);

    let git = walk.git_root.as_deref().and_then(git::read_repo);
    let manifest = walk.manifest.clone();
    let kind = manifest.as_ref().map_or_else(
        || preferred.unwrap_or(ProjectKind::Unknown),
        |m| m.kind.project_kind(),
    );

    let workspace = walk.workspace_root.as_ref().and_then(|root| {
        let manifest_dir = manifest.as_ref()?.path.parent()?;
        if manifest_dir == root {
            return None;
        }
        Some(Workspace {
            root: root.clone(),
            root_name: basename(root)?,
            package_label: manifest
                .as_ref()
                .and_then(|m| m.name.clone())
                .or_else(|| label_from_dir(manifest_dir))?,
        })
    });

    let (name, name_source) = resolve_name(
        input,
        &start,
        manifest.as_ref(),
        git.as_ref(),
        workspace.as_ref(),
    )?;
    let framework = framework::detect(&[input.cmdline, input.parent_cmdline], manifest.as_ref());
    let root = manifest
        .as_ref()
        .and_then(|m| m.path.parent().map(Path::to_path_buf))
        .or_else(|| git.as_ref().map(|g| g.repo_root.clone()))
        .unwrap_or(start);

    Some(ProjectInfo {
        name,
        name_source,
        root,
        manifest,
        kind,
        framework,
        git,
        workspace,
    })
}

fn resolve_name(
    input: &ProjectInput<'_>,
    start: &Path,
    manifest: Option<&Manifest>,
    git: Option<&GitInfo>,
    workspace: Option<&Workspace>,
) -> Option<(String, NameSource)> {
    if let Some(ws) = workspace {
        if ws.package_label != ws.root_name {
            return Some((
                format!("{}/{}", ws.root_name, ws.package_label),
                NameSource::Manifest,
            ));
        }
    }
    if let Some(name) = manifest.and_then(|m| m.name.clone()) {
        return Some((name, NameSource::Manifest));
    }
    if let Some(name) = git.and_then(|g| basename(&g.repo_root)) {
        return Some((name, NameSource::GitRoot));
    }
    if let Some(name) = label_from_dir(start) {
        return Some((name, NameSource::Directory));
    }
    let name = input.process_name.trim();
    (!name.is_empty()).then(|| (name.to_owned(), NameSource::ProcessName))
}

fn basename(path: &Path) -> Option<String> {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| !n.is_empty())
}

/// Basename, skipping structural or ignored directories (`apps/web` → `web`,
/// `repo/src` → `repo`).
fn label_from_dir(dir: &Path) -> Option<String> {
    let mut current = Some(dir);
    for _ in 0..3 {
        let d = current?;
        let name = basename(d)?;
        if !IGNORED_BASENAMES.contains(&name.as_str()) && !STRUCTURAL_DIRS.contains(&name.as_str())
        {
            return Some(name);
        }
        current = d.parent();
    }
    None
}

fn is_root_or_home(dir: &Path, home: Option<&Path>) -> bool {
    dir.parent().is_none() || home.is_some_and(|h| h == dir)
}

fn is_project_worthy(dir: &Path, home: Option<&Path>) -> bool {
    if is_root_or_home(dir, home) {
        return false;
    }
    // Anything under the home directory is the user's own work, except Library.
    if let Some(home) = home {
        if starts_with_fold(dir, home, cfg!(windows)) {
            return !HOME_THROWAWAY
                .iter()
                .any(|d| starts_with_fold(dir, &home.join(d), cfg!(windows)));
        }
    }
    !THROWAWAY_PREFIXES
        .iter()
        .any(|p| starts_with_fold(dir, Path::new(p), cfg!(windows)))
}

fn choose_start_dir(input: &ProjectInput<'_>) -> Option<PathBuf> {
    let candidates = [
        input.cwd,
        input.exe.and_then(Path::parent),
        input.parent_cwd,
    ];
    candidates
        .into_iter()
        .flatten()
        .find(|d| is_project_worthy(d, input.home))
        .map(Path::to_path_buf)
}

/// Runtime hinted by the process itself; breaks ties when a directory holds several
/// manifests (a Tauri app has both `package.json` and `Cargo.toml`).
fn preferred_kind(input: &ProjectInput<'_>) -> Option<ProjectKind> {
    let exe = input
        .exe
        .and_then(Path::file_name)
        .map_or_else(
            || input.process_name.to_owned(),
            |n| n.to_string_lossy().into_owned(),
        )
        .to_ascii_lowercase();
    let exe = exe.strip_suffix(".exe").unwrap_or(&exe);
    Some(match exe {
        "node" | "npm" | "npx" | "bun" | "deno" | "yarn" | "pnpm" | "next-server" => {
            ProjectKind::Node
        }
        "cargo" => ProjectKind::Rust,
        "go" | "air" => ProjectKind::Go,
        "ruby" | "puma" | "rails" | "bundle" => ProjectKind::Ruby,
        "php" | "php-fpm" => ProjectKind::Php,
        "dotnet" => ProjectKind::DotNet,
        "java" | "gradle" | "mvn" => ProjectKind::Java,
        "beam.smp" | "elixir" | "mix" => ProjectKind::Elixir,
        _ if exe.starts_with("python") || exe == "uvicorn" || exe == "gunicorn" => {
            ProjectKind::Python
        }
        _ if input
            .exe
            .is_some_and(|p| p.components().any(|c| c.as_os_str() == "target")) =>
        {
            ProjectKind::Rust
        }
        _ => return None,
    })
}

struct Walk {
    manifest: Option<Manifest>,
    git_root: Option<PathBuf>,
    workspace_root: Option<PathBuf>,
}

fn walk(start: &Path, home: Option<&Path>, preferred: Option<ProjectKind>) -> Walk {
    let mut result = Walk {
        manifest: None,
        git_root: None,
        workspace_root: None,
    };
    let mut dir = start.to_path_buf();
    for _ in 0..MAX_WALK_DEPTH {
        if is_root_or_home(&dir, home) {
            break;
        }
        if result.manifest.is_none() {
            result.manifest = manifests::read_dir(&dir, preferred);
        } else if result.workspace_root.is_none() && manifests::is_workspace_root(&dir) {
            result.workspace_root = Some(dir.clone());
        }
        if result.git_root.is_none() && dir.join(".git").exists() {
            result.git_root = Some(dir.clone());
        }
        // A `.git` bounds the workspace search; nothing above it belongs to this project.
        if result.git_root.is_some()
            && (result.manifest.is_some() || result.workspace_root.is_some())
        {
            break;
        }
        match dir.parent() {
            Some(parent) => dir = parent.to_path_buf(),
            None => break,
        }
    }
    result
}

mod manifests {
    use std::collections::BTreeMap;
    use std::path::Path;

    use super::{Manifest, ManifestKind, ProjectKind};

    /// Framework-relevant tokens searched (word-bounded) in free-form manifests.
    const KNOWN_TOKENS: &[&str] = &[
        "django",
        "fastapi",
        "flask",
        "uvicorn",
        "gunicorn",
        "rails",
        "sinatra",
        "phoenix",
        "actix-web",
        "axum",
        "rocket",
        "warp",
        "github.com/gin-gonic/gin",
        "github.com/gofiber/fiber",
        "github.com/labstack/echo",
        "github.com/go-chi/chi",
        "spring-boot",
        "Microsoft.AspNetCore",
    ];

    /// Manifest file names in default priority order.
    const ORDER: &[(&str, ManifestKind)] = &[
        ("package.json", ManifestKind::PackageJson),
        ("Cargo.toml", ManifestKind::CargoToml),
        ("go.mod", ManifestKind::GoMod),
        ("pyproject.toml", ManifestKind::PyProject),
        ("composer.json", ManifestKind::ComposerJson),
        ("Gemfile", ManifestKind::Gemfile),
        ("mix.exs", ManifestKind::MixExs),
        ("requirements.txt", ManifestKind::RequirementsTxt),
        ("pom.xml", ManifestKind::Maven),
        ("build.gradle", ManifestKind::Gradle),
        ("build.gradle.kts", ManifestKind::Gradle),
    ];

    pub(super) fn read_dir(dir: &Path, preferred: Option<ProjectKind>) -> Option<Manifest> {
        let present: Vec<(&str, ManifestKind)> = ORDER
            .iter()
            .copied()
            .filter(|(file, _)| dir.join(file).is_file())
            .collect();
        let chosen = present
            .iter()
            .find(|(_, kind)| Some(kind.project_kind()) == preferred)
            .or_else(|| present.first())
            .copied();
        if let Some((file, kind)) = chosen {
            return read_file(&dir.join(file), kind);
        }
        if preferred.is_none_or(|k| k == ProjectKind::DotNet) {
            return dotnet_project(dir);
        }
        None
    }

    pub(super) fn is_workspace_root(dir: &Path) -> bool {
        const MARKERS: &[&str] = &[
            "pnpm-workspace.yaml",
            "go.work",
            "lerna.json",
            "nx.json",
            "turbo.json",
        ];
        if MARKERS.iter().any(|m| dir.join(m).is_file()) {
            return true;
        }
        let package = dir.join("package.json");
        if package.is_file()
            && read_file(&package, ManifestKind::PackageJson).is_some_and(|m| m.workspace_root)
        {
            return true;
        }
        let cargo = dir.join("Cargo.toml");
        cargo.is_file()
            && read_file(&cargo, ManifestKind::CargoToml).is_some_and(|m| m.workspace_root)
    }

    fn read_file(path: &Path, kind: ManifestKind) -> Option<Manifest> {
        let text = read_bounded(path)?;
        let (name, deps, workspace_root) = match kind {
            ManifestKind::PackageJson => package_json(&text),
            ManifestKind::ComposerJson => composer_json(&text),
            ManifestKind::CargoToml => cargo_toml(&text),
            ManifestKind::GoMod => (go_mod_name(&text), token_deps(&text), false),
            ManifestKind::PyProject => (
                toml_name(&text, &["project", "tool.poetry"]),
                token_deps(&text),
                false,
            ),
            ManifestKind::MixExs => (mix_name(&text), token_deps(&text), false),
            ManifestKind::Gemfile
            | ManifestKind::RequirementsTxt
            | ManifestKind::Maven
            | ManifestKind::Gradle
            | ManifestKind::DotnetProject => (None, token_deps(&text), false),
        };
        Some(Manifest {
            path: path.to_path_buf(),
            kind,
            name: name.filter(|n| !n.is_empty()),
            deps,
            workspace_root,
        })
    }

    fn dotnet_project(dir: &Path) -> Option<Manifest> {
        let entry = std::fs::read_dir(dir).ok()?.flatten().find(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            name.ends_with(".csproj") || name.ends_with(".fsproj")
        })?;
        let path = entry.path();
        let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned());
        let text = read_bounded(&path).unwrap_or_default();
        Some(Manifest {
            path,
            kind: ManifestKind::DotnetProject,
            name: stem,
            deps: token_deps(&text),
            workspace_root: false,
        })
    }

    fn read_bounded(path: &Path) -> Option<String> {
        const MAX: u64 = 512 * 1024;
        let meta = std::fs::metadata(path).ok()?;
        if meta.len() > MAX {
            return None;
        }
        std::fs::read_to_string(path).ok()
    }

    type Parsed = (Option<String>, BTreeMap<String, String>, bool);

    fn json_deps(value: &serde_json::Value, keys: &[&str]) -> BTreeMap<String, String> {
        let mut deps = BTreeMap::new();
        for key in keys {
            if let Some(map) = value.get(key).and_then(|v| v.as_object()) {
                for (name, version) in map {
                    deps.insert(name.clone(), version.as_str().unwrap_or("").to_owned());
                }
            }
        }
        deps
    }

    fn package_json(text: &str) -> Parsed {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
            return (None, BTreeMap::new(), false);
        };
        let name = value
            .get("name")
            .and_then(|n| n.as_str())
            .map(|n| n.rsplit('/').next().unwrap_or(n).to_owned());
        let deps = json_deps(
            &value,
            &[
                "dependencies",
                "devDependencies",
                "peerDependencies",
                "optionalDependencies",
            ],
        );
        let workspace_root = value.get("workspaces").is_some();
        (name, deps, workspace_root)
    }

    fn composer_json(text: &str) -> Parsed {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
            return (None, BTreeMap::new(), false);
        };
        let name = value
            .get("name")
            .and_then(|n| n.as_str())
            .map(|n| n.rsplit('/').next().unwrap_or(n).to_owned());
        (name, json_deps(&value, &["require", "require-dev"]), false)
    }

    /// Minimal TOML line scanner: `(section, key, value)` triples, quotes stripped.
    fn toml_entries(text: &str) -> Vec<(String, String, String)> {
        let mut section = String::new();
        let mut out = Vec::new();
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(inner) = line.strip_prefix('[').and_then(|l| l.split(']').next()) {
                inner
                    .trim()
                    .trim_matches('[')
                    .trim()
                    .clone_into(&mut section);
                continue;
            }
            if let Some((key, value)) = line.split_once('=') {
                let key = key.trim().trim_matches('"').to_owned();
                let value = value
                    .trim()
                    .split('#')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .trim_matches('"')
                    .to_owned();
                out.push((section.clone(), key, value));
            }
        }
        out
    }

    fn toml_name(text: &str, sections: &[&str]) -> Option<String> {
        let entries = toml_entries(text);
        sections.iter().find_map(|s| {
            entries
                .iter()
                .find(|(section, key, _)| section == s && key == "name")
                .map(|(_, _, value)| value.clone())
        })
    }

    fn cargo_toml(text: &str) -> Parsed {
        let entries = toml_entries(text);
        let name = entries
            .iter()
            .find(|(s, k, _)| s == "package" && k == "name")
            .map(|(_, _, v)| v.clone());
        let workspace_root = entries.iter().any(|(s, _, _)| s == "workspace")
            || text.lines().any(|l| l.trim() == "[workspace]");
        let mut deps = BTreeMap::new();
        for (section, key, value) in &entries {
            if section.ends_with("dependencies") {
                deps.insert(key.clone(), value.clone());
            } else if let Some(dep) = section.strip_prefix("dependencies.") {
                if key == "version" {
                    deps.insert(dep.to_owned(), value.clone());
                } else {
                    deps.entry(dep.to_owned()).or_default();
                }
            }
        }
        (name, deps, workspace_root)
    }

    fn go_mod_name(text: &str) -> Option<String> {
        let module = text
            .lines()
            .find_map(|l| l.trim().strip_prefix("module "))?;
        module.trim().rsplit('/').next().map(str::to_owned)
    }

    fn mix_name(text: &str) -> Option<String> {
        let idx = text.find("app:")?;
        let rest = text[idx + 4..].trim_start().strip_prefix(':')?;
        let name: String = rest
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        (!name.is_empty()).then_some(name)
    }

    /// Word-bounded search for framework tokens in free-form manifests.
    fn token_deps(text: &str) -> BTreeMap<String, String> {
        let lower = text.to_ascii_lowercase();
        KNOWN_TOKENS
            .iter()
            .filter(|token| contains_word(&lower, &token.to_ascii_lowercase()))
            .map(|token| ((*token).to_owned(), String::new()))
            .collect()
    }

    fn contains_word(haystack: &str, needle: &str) -> bool {
        let is_boundary =
            |c: Option<char>| c.is_none_or(|c| !(c.is_alphanumeric() || c == '_' || c == '.'));
        let mut from = 0;
        while let Some(pos) = haystack[from..].find(needle) {
            let start = from + pos;
            let end = start + needle.len();
            if is_boundary(haystack[..start].chars().next_back())
                && is_boundary(haystack[end..].chars().next())
            {
                return true;
            }
            from = end;
        }
        false
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn cargo_toml_parses_name_deps_and_workspace() {
            let text = "[package]\nname = \"api\"\n\n[dependencies]\naxum = \"0.7\"\ntokio = { version = \"1\" }\n\n[dependencies.serde]\nversion = \"1\"\n";
            let (name, deps, ws) = cargo_toml(text);
            assert_eq!(name.as_deref(), Some("api"));
            assert_eq!(deps.get("axum").map(String::as_str), Some("0.7"));
            assert!(deps.contains_key("serde"));
            assert!(!ws);
            assert!(cargo_toml("[workspace]\nmembers = [\"a\"]\n").2);
        }

        #[test]
        fn word_boundaries_avoid_false_positives() {
            assert!(contains_word("flask==3.0", "flask"));
            assert!(!contains_word("flasky-things", "flask"));
            assert!(contains_word(
                "require github.com/gin-gonic/gin v1.9",
                "github.com/gin-gonic/gin"
            ));
        }

        #[test]
        fn package_json_strips_scope_and_reads_workspaces() {
            let (name, deps, ws) = package_json(
                r#"{"name":"@acme/web","workspaces":["apps/*"],"dependencies":{"next":"^15"}}"#,
            );
            assert_eq!(name.as_deref(), Some("web"));
            assert_eq!(deps.get("next").map(String::as_str), Some("^15"));
            assert!(ws);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, content: &str) {
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        std::fs::write(path, content).expect("write");
    }

    fn input<'a>(cwd: &'a Path, home: &'a Path) -> ProjectInput<'a> {
        ProjectInput {
            cwd: Some(cwd),
            home: Some(home),
            process_name: "node",
            ..ProjectInput::default()
        }
    }

    #[test]
    fn monorepo_package_gets_repo_slash_package_name() {
        let tmp = tempfile::tempdir().expect("tmp");
        let home = tmp.path().join("home");
        let repo = home.join("code/acme");
        write(
            &repo.join("package.json"),
            r#"{"name":"acme-root","workspaces":["apps/*"]}"#,
        );
        write(&repo.join(".git/HEAD"), "ref: refs/heads/main\n");
        write(
            &repo.join("apps/web/package.json"),
            r#"{"name":"web","dependencies":{"next":"^15.1.0"}}"#,
        );

        let info = infer(&input(&repo.join("apps/web"), &home)).expect("project");
        assert_eq!(info.name, "acme/web");
        assert_eq!(info.kind, ProjectKind::Node);
        assert_eq!(info.git.as_ref().and_then(GitInfo::branch), Some("main"));
        assert_eq!(
            info.framework
                .as_ref()
                .map(FrameworkTag::display)
                .as_deref(),
            Some("Next.js 15")
        );
        assert_eq!(
            info.workspace.as_ref().map(|w| w.root.as_path()),
            Some(repo.as_path())
        );
    }

    #[test]
    fn rust_service_inside_js_monorepo_is_rust() {
        let tmp = tempfile::tempdir().expect("tmp");
        let home = tmp.path().join("home");
        let repo = home.join("mono");
        write(
            &repo.join("package.json"),
            r#"{"name":"mono","workspaces":["apps/*"]}"#,
        );
        write(
            &repo.join("services/api/Cargo.toml"),
            "[package]\nname = \"api\"\n[dependencies]\naxum = \"0.7\"\n",
        );
        let src = repo.join("services/api/src");
        let mut i = input(&src, &home);
        i.process_name = "api";
        i.exe = Some(Path::new("/x/mono/services/api/target/debug/api"));
        let info = infer(&i).expect("project");
        assert_eq!(info.kind, ProjectKind::Rust);
        assert_eq!(info.name, "mono/api");
        assert_eq!(info.framework.map(|f| f.framework), Some(Framework::Axum));
    }

    #[test]
    fn stops_below_home_and_ignores_stray_manifest() {
        let tmp = tempfile::tempdir().expect("tmp");
        let home = tmp.path().join("home");
        write(&home.join("package.json"), r#"{"name":"stray"}"#);
        let project = home.join("plain-dir");
        std::fs::create_dir_all(&project).expect("mkdir");
        let info = infer(&input(&project, &home)).expect("project");
        assert_eq!(info.name, "plain-dir");
        assert_eq!(info.name_source, NameSource::Directory);
        assert!(info.manifest.is_none());
    }

    #[test]
    fn throwaway_cwd_falls_back_to_parent_cwd() {
        let tmp = tempfile::tempdir().expect("tmp");
        let home = tmp.path().join("home");
        let repo = home.join("app");
        write(
            &repo.join("go.mod"),
            "module github.com/acme/app\n\nrequire github.com/gin-gonic/gin v1.9.1\n",
        );
        let mut i = input(Path::new("/"), &home);
        i.parent_cwd = Some(&repo);
        i.process_name = "app";
        let info = infer(&i).expect("project");
        assert_eq!(info.name, "app");
        assert_eq!(info.kind, ProjectKind::Go);
        assert_eq!(info.framework.map(|f| f.framework), Some(Framework::Gin));
    }

    #[test]
    fn tauri_dir_prefers_runtime_of_process() {
        let tmp = tempfile::tempdir().expect("tmp");
        let home = tmp.path().join("home");
        let repo = home.join("desktop");
        write(
            &repo.join("package.json"),
            r#"{"name":"desktop-ui","dependencies":{"vite":"^5"}}"#,
        );
        write(
            &repo.join("Cargo.toml"),
            "[package]\nname = \"desktop-core\"\n",
        );
        let node = infer(&input(&repo, &home)).expect("node");
        assert_eq!(node.name, "desktop-ui");
        let mut i = input(&repo, &home);
        i.process_name = "cargo";
        let rust = infer(&i).expect("rust");
        assert_eq!(rust.name, "desktop-core");
    }

    use super::framework::Framework;

    #[test]
    fn throwaway_folders_are_not_projects() {
        let home = Path::new("/home/me");
        assert!(is_project_worthy(
            Path::new("/home/me/code/api"),
            Some(home)
        ));
        assert!(!is_project_worthy(
            Path::new("/home/me/AppData/Local/Temp/x"),
            Some(home)
        ));
        assert!(!is_project_worthy(
            Path::new("/home/me/Library/Caches/x"),
            Some(home)
        ));
        for dir in ["/var/tmp/x", "/run/user/1000/x", "/snap/code/1/x", "/tmp/x"] {
            assert!(!is_project_worthy(Path::new(dir), Some(home)), "{dir}");
        }
    }

    #[test]
    fn folded_prefix_ignores_case() {
        assert!(starts_with_fold(
            Path::new("/Tmp/x"),
            Path::new("/tmp"),
            true
        ));
        assert!(!starts_with_fold(
            Path::new("/Tmp/x"),
            Path::new("/tmp"),
            false
        ));
        assert!(!starts_with_fold(
            Path::new("/tmpx"),
            Path::new("/tmp"),
            true
        ));
    }
}
