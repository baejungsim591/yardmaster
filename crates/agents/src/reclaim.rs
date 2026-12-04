//! The machine Reclaim resolves its catalog against, built from the user's settings:
//! project build output under the folders agents were started in (when
//! [`AppSettings::reclaim_agent_folders`] is on) and the folders the user added, and
//! old installers in Downloads when that is on. The app and the CLI both build their
//! [`Env`] here, so they always list the same targets.

use std::path::{Path, PathBuf};

use yardmaster_core::AppSettings;
use yardmaster_space::Env;

use crate::config::{known_project_folders, ConfigRoots};

/// This machine's [`Env`] with the project folders and Downloads choice from `app`.
/// `None` without a home folder.
#[must_use]
pub fn reclaim_env(app: &AppSettings) -> Option<Env> {
    let env = Env::current()?;
    let agent_folders = if app.reclaim_agent_folders {
        ConfigRoots::detect()
            .map(|roots| known_project_folders(&roots))
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    Some(with_settings(env, app, agent_folders))
}

/// `env` with `agent_folders` and the user's own folders as project roots, and the
/// Downloads choice. Pure, for tests.
#[must_use]
pub fn with_settings(env: Env, app: &AppSettings, agent_folders: Vec<PathBuf>) -> Env {
    let own: Vec<PathBuf> = app
        .reclaim_roots
        .iter()
        .filter_map(|r| expand(&env.home, r))
        .collect();
    let downloads = app.reclaim_downloads;
    env.with_projects(agent_folders.into_iter().chain(own))
        .with_downloads(downloads)
}

/// A folder the user typed: `~` and `~/x` are resolved against `home`; anything else
/// must already be absolute. Surrounding spaces are ignored.
#[must_use]
pub fn expand(home: &Path, typed: &str) -> Option<PathBuf> {
    let typed = typed.trim();
    if typed == "~" {
        return Some(home.to_path_buf());
    }
    if let Some(rest) = typed
        .strip_prefix("~/")
        .or_else(|| typed.strip_prefix("~\\"))
    {
        return Some(home.join(rest));
    }
    let p = PathBuf::from(typed);
    p.is_absolute().then_some(p)
}

/// Checks a folder the user typed for "Also look in": it must be a full path (or
/// start with `~/`), exist, be a folder, and lie below the home folder's level (not
/// the home folder, `/`, or a folder above home). Returns it as it is stored: `~/x`
/// under home, the full path elsewhere. The message on error is for the user.
///
/// # Errors
///
/// A sentence saying what is wrong with the folder.
pub fn check_root(home: &Path, typed: &str) -> Result<String, String> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Err("Type a folder, like ~/code.".to_owned());
    }
    let Some(path) = expand(home, typed) else {
        return Err("Use a full path, like ~/code.".to_owned());
    };
    if path
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err("Use the folder's own path, without \"..\".".to_owned());
    }
    if home.starts_with(&path) {
        return Err(if path == home {
            "That is your whole home folder; pick the folder that holds your projects."
        } else {
            "That folder holds your home folder; pick the folder that holds your projects."
        }
        .to_owned());
    }
    let shown = match path.strip_prefix(home) {
        Ok(rel) => format!("~/{}", rel.display()),
        Err(_) => path.display().to_string(),
    };
    match std::fs::metadata(&path) {
        Ok(m) if m.is_dir() => Ok(shown),
        Ok(_) => Err(format!("{shown} is a file, not a folder.")),
        Err(_) => Err(format!("No folder at {shown}.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use yardmaster_space::Os;

    #[test]
    fn typed_folders_expand_against_home() {
        let home = Path::new("/Users/me");
        assert_eq!(expand(home, " ~/code "), Some(home.join("code")));
        assert_eq!(expand(home, "~"), Some(home.to_path_buf()));
        assert_eq!(
            expand(home, "/Volumes/src"),
            Some(PathBuf::from("/Volumes/src"))
        );
        assert_eq!(expand(home, "code"), None);
        assert_eq!(expand(home, ""), None);
    }

    #[test]
    fn settings_become_roots_and_downloads() {
        let env = Env::new("/Users/me", Os::Mac, &[]);
        let app = AppSettings {
            reclaim_roots: vec!["~/code".into(), "~".into(), "rel".into()],
            reclaim_downloads: true,
            ..AppSettings::default()
        };
        let got = with_settings(
            env,
            &app,
            vec![
                PathBuf::from("/Users/me/code/site"),
                PathBuf::from("/Users/me/work/api"),
            ],
        );
        assert_eq!(
            got.project_roots(),
            [
                PathBuf::from("/Users/me/code"),
                PathBuf::from("/Users/me/work/api")
            ]
        );
        assert!(got.downloads());
    }

    #[test]
    fn typed_roots_are_checked() {
        let home = std::env::temp_dir().join(format!("ym-reclaim-root-{}", std::process::id()));
        std::fs::create_dir_all(home.join("code")).unwrap();
        std::fs::write(home.join("file.txt"), b"x").unwrap();
        assert_eq!(check_root(&home, "~/code"), Ok("~/code".to_owned()));
        let full = home.join("code").display().to_string();
        assert_eq!(check_root(&home, &full), Ok("~/code".to_owned()));
        assert_eq!(
            check_root(&home, "~/cod"),
            Err("No folder at ~/cod.".to_owned())
        );
        assert!(check_root(&home, "~/file.txt")
            .unwrap_err()
            .contains("is a file"));
        assert!(check_root(&home, "~")
            .unwrap_err()
            .contains("whole home folder"));
        assert!(check_root(&home, "/")
            .unwrap_err()
            .contains("holds your home folder"));
        assert!(check_root(&home, "code").unwrap_err().contains("full path"));
        assert!(check_root(&home, "~/code/../..")
            .unwrap_err()
            .contains(".."));
        assert!(check_root(&home, "  ").is_err());
        std::fs::remove_dir_all(&home).unwrap();
    }
}
