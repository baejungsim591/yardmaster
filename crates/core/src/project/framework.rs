//! Framework and runtime recognition.
//!
//! Order of confidence: the command actually running (basename match only, never a
//! substring of the whole command line), then declared dependencies, then nothing.
//! Tables adapted from portman `ProjectDetector.swift` (MIT), WhatThePort
//! `ProjectResolver.swift` (MIT-claimed), PortNanny `PortScanner.swift` (MIT), and
//! PortPilot `projectScanner.js` (MIT).

use serde::{Deserialize, Serialize};

use super::{Manifest, ManifestKind};

/// Known frameworks and dev tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[allow(missing_docs)]
pub enum Framework {
    NextJs,
    Nuxt,
    Remix,
    ReactRouter,
    Astro,
    SvelteKit,
    Expo,
    Angular,
    Vite,
    Webpack,
    CreateReactApp,
    Storybook,
    Hono,
    Express,
    Fastify,
    Nest,
    TanStackStart,
    Electron,
    Django,
    FastApi,
    Flask,
    Uvicorn,
    Gunicorn,
    Rails,
    Sinatra,
    Laravel,
    Symfony,
    Phoenix,
    ActixWeb,
    Axum,
    Rocket,
    Warp,
    Gin,
    Fiber,
    Echo,
    Chi,
    SpringBoot,
    AspNetCore,
    Air,
}

impl Framework {
    /// Human-readable label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::NextJs => "Next.js",
            Self::Nuxt => "Nuxt",
            Self::Remix => "Remix",
            Self::ReactRouter => "React Router",
            Self::Astro => "Astro",
            Self::SvelteKit => "SvelteKit",
            Self::Expo => "Expo",
            Self::Angular => "Angular",
            Self::Vite => "Vite",
            Self::Webpack => "Webpack",
            Self::CreateReactApp => "Create React App",
            Self::Storybook => "Storybook",
            Self::Hono => "Hono",
            Self::Express => "Express",
            Self::Fastify => "Fastify",
            Self::Nest => "NestJS",
            Self::TanStackStart => "TanStack Start",
            Self::Electron => "Electron",
            Self::Django => "Django",
            Self::FastApi => "FastAPI",
            Self::Flask => "Flask",
            Self::Uvicorn => "Uvicorn",
            Self::Gunicorn => "Gunicorn",
            Self::Rails => "Rails",
            Self::Sinatra => "Sinatra",
            Self::Laravel => "Laravel",
            Self::Symfony => "Symfony",
            Self::Phoenix => "Phoenix",
            Self::ActixWeb => "Actix Web",
            Self::Axum => "Axum",
            Self::Rocket => "Rocket",
            Self::Warp => "Warp",
            Self::Gin => "Gin",
            Self::Fiber => "Fiber",
            Self::Echo => "Echo",
            Self::Chi => "Chi",
            Self::SpringBoot => "Spring Boot",
            Self::AspNetCore => "ASP.NET Core",
            Self::Air => "Air",
        }
    }
}

/// How a framework was recognised.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameworkSource {
    /// The running command names the tool (highest confidence).
    Cmdline,
    /// Declared as a dependency in the project manifest.
    Dependency,
}

/// A recognised framework with optional major version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameworkTag {
    /// Which framework.
    pub framework: Framework,
    /// Major version when it could be read from the manifest or command line.
    pub version_major: Option<u32>,
    /// Evidence used.
    pub source: FrameworkSource,
}

impl FrameworkTag {
    /// `Next.js 14` style label.
    #[must_use]
    pub fn display(&self) -> String {
        match self.version_major {
            Some(v) => format!("{} {v}", self.framework.label()),
            None => self.framework.label().to_owned(),
        }
    }
}

/// Executable basenames (argv tokens) that unambiguously name a tool.
const CMD_BASENAMES: &[(&str, Framework)] = &[
    ("storybook", Framework::Storybook),
    ("next", Framework::NextJs),
    ("next-server", Framework::NextJs),
    ("nuxt", Framework::Nuxt),
    ("nuxi", Framework::Nuxt),
    ("remix", Framework::Remix),
    ("react-router", Framework::ReactRouter),
    ("astro", Framework::Astro),
    ("vite", Framework::Vite),
    ("webpack", Framework::Webpack),
    ("webpack-dev-server", Framework::Webpack),
    ("ng", Framework::Angular),
    ("expo", Framework::Expo),
    ("nest", Framework::Nest),
    ("react-scripts", Framework::CreateReactApp),
    ("uvicorn", Framework::Uvicorn),
    ("gunicorn", Framework::Gunicorn),
    ("flask", Framework::Flask),
    ("fastapi", Framework::FastApi),
    ("django-admin", Framework::Django),
    ("rails", Framework::Rails),
    ("puma", Framework::Rails),
    ("air", Framework::Air),
];

/// JavaScript dependency → framework, most specific first (portman ∪ WhatThePort).
const JS_DEPS: &[(&str, Framework)] = &[
    ("next", Framework::NextJs),
    ("nuxt", Framework::Nuxt),
    ("@remix-run/dev", Framework::Remix),
    ("@react-router/dev", Framework::ReactRouter),
    ("@sveltejs/kit", Framework::SvelteKit),
    ("astro", Framework::Astro),
    ("expo", Framework::Expo),
    ("@angular/core", Framework::Angular),
    ("@nestjs/core", Framework::Nest),
    ("@tanstack/react-start", Framework::TanStackStart),
    ("@tanstack/start", Framework::TanStackStart),
    ("react-scripts", Framework::CreateReactApp),
    ("hono", Framework::Hono),
    ("fastify", Framework::Fastify),
    ("express", Framework::Express),
    ("vite", Framework::Vite),
    ("electron", Framework::Electron),
];

const PYTHON_DEPS: &[(&str, Framework)] = &[
    ("django", Framework::Django),
    ("fastapi", Framework::FastApi),
    ("flask", Framework::Flask),
    ("uvicorn", Framework::Uvicorn),
    ("gunicorn", Framework::Gunicorn),
];

const RUBY_DEPS: &[(&str, Framework)] =
    &[("rails", Framework::Rails), ("sinatra", Framework::Sinatra)];

const PHP_DEPS: &[(&str, Framework)] = &[
    ("laravel/framework", Framework::Laravel),
    ("symfony/framework-bundle", Framework::Symfony),
];

const RUST_DEPS: &[(&str, Framework)] = &[
    ("actix-web", Framework::ActixWeb),
    ("axum", Framework::Axum),
    ("rocket", Framework::Rocket),
    ("warp", Framework::Warp),
];

const GO_DEPS: &[(&str, Framework)] = &[
    ("github.com/gin-gonic/gin", Framework::Gin),
    ("github.com/gofiber/fiber", Framework::Fiber),
    ("github.com/labstack/echo", Framework::Echo),
    ("github.com/go-chi/chi", Framework::Chi),
];

const ELIXIR_DEPS: &[(&str, Framework)] = &[("phoenix", Framework::Phoenix)];

const JAVA_DEPS: &[(&str, Framework)] = &[("spring-boot", Framework::SpringBoot)];

const DOTNET_DEPS: &[(&str, Framework)] = &[("Microsoft.AspNetCore", Framework::AspNetCore)];

/// Recognise the framework from the running command lines (listener first, then its
/// parent, because `next-server` rewrites its argv) and the manifest.
#[must_use]
pub fn detect(cmdlines: &[&[String]], manifest: Option<&Manifest>) -> Option<FrameworkTag> {
    for cmdline in cmdlines {
        if let Some(tag) = from_cmdline(cmdline) {
            return Some(tag);
        }
    }
    manifest.and_then(from_manifest)
}

fn basename(token: &str) -> &str {
    token.rsplit(['/', '\\']).next().unwrap_or(token)
}

fn from_cmdline(cmdline: &[String]) -> Option<FrameworkTag> {
    let has = |needle: &str| cmdline.iter().any(|a| a == needle);
    // Composite rules first.
    if has("manage.py") && has("runserver") {
        return Some(tag(Framework::Django, None, FrameworkSource::Cmdline));
    }
    if has("artisan") && has("serve") {
        return Some(tag(Framework::Laravel, None, FrameworkSource::Cmdline));
    }
    if has("phx.server") {
        return Some(tag(Framework::Phoenix, None, FrameworkSource::Cmdline));
    }
    for (index, arg) in cmdline.iter().enumerate() {
        // Skip flags and values that follow flags; tool names are bare tokens or paths.
        if arg.starts_with('-') {
            continue;
        }
        let base = basename(arg);
        let base = base
            .strip_suffix(".js")
            .or_else(|| base.strip_suffix(".mjs"))
            .unwrap_or(base);
        if let Some((_, framework)) = CMD_BASENAMES.iter().find(|(name, _)| *name == base) {
            let version = version_from_title(cmdline.get(index + 1).map(String::as_str))
                .or_else(|| version_from_title(arg.split_once(' ').map(|(_, rest)| rest)));
            return Some(tag(*framework, version, FrameworkSource::Cmdline));
        }
        // `next-server (v14.2.3)` arrives as one token when the title was rewritten.
        if let Some((head, rest)) = arg.split_once(' ') {
            if let Some((_, framework)) = CMD_BASENAMES
                .iter()
                .find(|(name, _)| *name == basename(head))
            {
                return Some(tag(
                    *framework,
                    version_from_title(Some(rest)),
                    FrameworkSource::Cmdline,
                ));
            }
        }
    }
    None
}

/// `(v14.2.3)` → 14.
fn version_from_title(text: Option<&str>) -> Option<u32> {
    let text = text?.trim().trim_start_matches('(').trim_start_matches('v');
    major_of(text)
}

/// Leading major number of a version string such as `^15.0.2` or `>=4.2`.
fn major_of(version: &str) -> Option<u32> {
    let digits: String = version
        .trim_start_matches(['^', '~', '>', '<', '=', ' ', 'v'])
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

fn from_manifest(manifest: &Manifest) -> Option<FrameworkTag> {
    let table: &[(&str, Framework)] = match manifest.kind {
        ManifestKind::PackageJson => JS_DEPS,
        ManifestKind::PyProject | ManifestKind::RequirementsTxt => PYTHON_DEPS,
        ManifestKind::Gemfile => RUBY_DEPS,
        ManifestKind::ComposerJson => PHP_DEPS,
        ManifestKind::CargoToml => RUST_DEPS,
        ManifestKind::GoMod => GO_DEPS,
        ManifestKind::MixExs => ELIXIR_DEPS,
        ManifestKind::Maven | ManifestKind::Gradle => JAVA_DEPS,
        ManifestKind::DotnetProject => DOTNET_DEPS,
    };
    for (dep, framework) in table {
        if let Some(version) = manifest.deps.get(*dep) {
            return Some(tag(
                *framework,
                major_of(version),
                FrameworkSource::Dependency,
            ));
        }
    }
    None
}

fn tag(framework: Framework, version_major: Option<u32>, source: FrameworkSource) -> FrameworkTag {
    FrameworkTag {
        framework,
        version_major,
        source,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    fn strings(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    fn manifest(kind: ManifestKind, deps: &[(&str, &str)]) -> Manifest {
        Manifest {
            path: PathBuf::from("/p/manifest"),
            kind,
            name: None,
            deps: deps
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect::<BTreeMap<_, _>>(),
            workspace_root: false,
        }
    }

    #[test]
    fn rewritten_next_title_yields_version() {
        let cmd = strings(&["next-server (v14.2.3)"]);
        let tag = detect(&[&cmd], None).expect("next");
        assert_eq!(tag.framework, Framework::NextJs);
        assert_eq!(tag.version_major, Some(14));
        assert_eq!(tag.display(), "Next.js 14");
    }

    #[test]
    fn matches_basename_not_substring() {
        let chrome = strings(&[
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "--type=gpu",
        ]);
        assert!(detect(&[&chrome], None).is_none());
        let vite = strings(&["node", "/repo/node_modules/.bin/vite", "--port", "5173"]);
        assert_eq!(
            detect(&[&vite], None).map(|t| t.framework),
            Some(Framework::Vite)
        );
        let nextcloud = strings(&["node", "/srv/nextcloud/server.js"]);
        assert!(detect(&[&nextcloud], None).is_none());
    }

    #[test]
    fn parent_cmdline_is_consulted() {
        let listener = strings(&["node"]);
        let parent = strings(&["sh", "-c", "next", "dev"]);
        assert_eq!(
            detect(&[&listener, &parent], None).map(|t| t.framework),
            Some(Framework::NextJs)
        );
    }

    #[test]
    fn django_runserver_composite_rule() {
        let cmd = strings(&["python", "manage.py", "runserver", "0.0.0.0:8000"]);
        assert_eq!(
            detect(&[&cmd], None).map(|t| t.framework),
            Some(Framework::Django)
        );
    }

    #[test]
    fn dependency_table_with_major_version() {
        let m = manifest(
            ManifestKind::PackageJson,
            &[("react", "^18"), ("next", "^15.0.2")],
        );
        let tag = detect(&[], Some(&m)).expect("next from deps");
        assert_eq!(tag.framework, Framework::NextJs);
        assert_eq!(tag.version_major, Some(15));
        assert_eq!(tag.source, FrameworkSource::Dependency);
    }

    #[test]
    fn rust_and_go_dependency_tables() {
        let rust = manifest(ManifestKind::CargoToml, &[("axum", "0.7")]);
        assert_eq!(
            detect(&[], Some(&rust)).map(|t| t.framework),
            Some(Framework::Axum)
        );
        let go = manifest(
            ManifestKind::GoMod,
            &[("github.com/gin-gonic/gin", "v1.9.1")],
        );
        assert_eq!(
            detect(&[], Some(&go)).map(|t| t.framework),
            Some(Framework::Gin)
        );
    }
}
