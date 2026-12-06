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
    let excluded: Vec<PathBuf> = app
        .reclaim_exclude
        .iter()
        .filter_map(|r| expand(&env.home, r))
        .collect();
    let downloads = app.reclaim_downloads;
    env.with_projects(agent_folders.into_iter().chain(own))
        .with_downloads(downloads)
        .with_excluded(excluded)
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
            "That is your whole home folder; pick a folder inside it."
        } else {
            "That folder holds your home folder; pick a folder inside it."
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

/// The project roots a settings change asks for, each new one vetted by
/// [`check_root`] and stored in its checked form; roots already saved stay as they are
/// (a folder that was there may be gone for now, and `projects::roots` skips it).
/// Duplicates are dropped.
///
/// # Errors
///
/// The first new root that is not a usable folder, with why.
pub fn check_roots(home: &Path, saved: &[String], asked: &[String]) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for root in asked {
        let root = if saved.contains(root) {
            root.clone()
        } else {
            check_root(home, root).map_err(|e| format!("{}: {e}", root.trim()))?
        };
        if !out.contains(&root) {
            out.push(root);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use yardmaster_space::Os;

    /// An absolute path on this system: `/a/b` on Unix, `C:/a/b` on Windows.
    fn abs(path: &str) -> PathBuf {
        if cfg!(windows) {
            PathBuf::from(format!("C:{path}"))
        } else {
            PathBuf::from(path)
        }
    }

    #[test]
    fn typed_folders_expand_against_home() {
        let home = abs("/Users/me");
        let home = home.as_path();
        assert_eq!(expand(home, " ~/code "), Some(home.join("code")));
        assert_eq!(expand(home, "~"), Some(home.to_path_buf()));
        assert_eq!(
            expand(home, &abs("/Volumes/src").display().to_string()),
            Some(abs("/Volumes/src"))
        );
        assert_eq!(expand(home, "code"), None);
        assert_eq!(expand(home, ""), None);
    }

    #[test]
    fn settings_become_roots_and_downloads() {
        let home = abs("/Users/me");
        let env = Env::new(home.clone(), Os::Mac, &[]);
        let app = AppSettings {
            reclaim_roots: vec!["~/code".into(), "~".into(), "rel".into()],
            reclaim_downloads: true,
            reclaim_exclude: vec![
                "~/code/keep".into(),
                "~".into(),
                abs("/Volumes/x").display().to_string(),
            ],
            ..AppSettings::default()
        };
        let got = with_settings(
            env,
            &app,
            vec![abs("/Users/me/code/site"), abs("/Users/me/work/api")],
        );
        assert_eq!(
            got.project_roots(),
            [abs("/Users/me/code"), abs("/Users/me/work/api")]
        );
        assert!(got.downloads());
        // `~/code/keep` joins onto home the way `expand` does (`C:/Users/me\\code/keep` on
        // Windows), so compare against the same join.
        assert_eq!(got.excluded(), [home.join("code/keep"), abs("/Volumes/x")]);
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
        // The top of home's drive: `/` on Unix, `C:\` on Windows.
        let top = home.ancestors().last().unwrap().display().to_string();
        assert!(check_root(&home, &top)
            .unwrap_err()
            .contains("holds your home folder"));
        assert!(check_root(&home, "code").unwrap_err().contains("full path"));
        assert!(check_root(&home, "~/code/../..")
            .unwrap_err()
            .contains(".."));
        assert!(check_root(&home, "  ").is_err());
        std::fs::remove_dir_all(&home).unwrap();
    }
    #[test]
    fn only_new_roots_are_checked_when_settings_change() {
        let home = std::env::temp_dir().join(format!("ym-reclaim-roots-{}", std::process::id()));
        std::fs::create_dir_all(home.join("code")).unwrap();
        let saved = vec!["~/gone".to_owned()];
        let full = home.join("code").display().to_string();
        assert_eq!(
            check_roots(
                &home,
                &saved,
                &["~/gone".into(), full.clone(), "~/code".into()]
            ),
            Ok(vec!["~/gone".to_owned(), "~/code".to_owned()])
        );
        assert_eq!(
            check_roots(&home, &saved, &["~".into()]).unwrap_err(),
            "~: That is your whole home folder; pick a folder inside it."
        );
        assert!(check_roots(&home, &saved, &["/".into()]).is_err());
        assert!(check_roots(&home, &saved, &["rel".into()]).is_err());
        assert_eq!(check_roots(&home, &saved, &[]), Ok(Vec::new()));
        std::fs::remove_dir_all(&home).unwrap();
    }
}
