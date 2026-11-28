//! `yardmaster settings`: Yardmaster's own config file (the one the tray app shares).
//! `settings` prints it, `settings get <key>` and `settings set <key> <value>` read and
//! change one scalar app setting, and `settings protect add|remove <name>` edits the
//! extra protected process names. Values are checked by deserialising the whole
//! `AppSettings` again, so the accepted spellings are exactly the serde names the app
//! writes. No secret is ever accepted here: none of these settings holds one.

use anyhow::{bail, Context};
use clap::Subcommand;
use serde_json::{Map, Value};
use yardmaster_core::config::AppSettings;
use yardmaster_core::redact::strip_control;
use yardmaster_core::Config;

#[derive(Subcommand)]
pub(crate) enum SettingsAction {
    /// Print one app setting (`yardmaster settings keys` lists them)
    Get {
        /// The setting, as the config file names it (e.g. `theme`)
        key: String,
    },
    /// Change one app setting, e.g. `settings set theme dark`
    ///
    /// The accepted values are the ones the config file holds: `true`/`false` for
    /// toggles, a number for sizes, and the lowercase or snake_case name for choices
    /// (`claude_limits_source` auto|oauth|web|cli|off, `keychain_access`
    /// never|on_click|always, …). `none` clears an optional text setting. A wrong value
    /// is refused with the list of accepted ones. Lists (`limits_order`, `menu_bar`)
    /// are edited in the app.
    Set {
        /// The setting, as the config file names it
        key: String,
        /// The new value
        value: String,
    },
    /// List the app settings that `get` and `set` take, with their current values
    Keys,
    /// Add or remove a process name that is never stopped without `--allow-protected`
    Protect {
        #[command(subcommand)]
        action: ProtectAction,
    },
}

#[derive(Subcommand)]
pub(crate) enum ProtectAction {
    /// Protect processes whose name or executable contains this text (case-insensitive)
    Add {
        /// A process name or part of one (e.g. `my-daemon`)
        name: String,
    },
    /// Stop protecting a name added with `protect add`
    Remove {
        /// The name, as `yardmaster settings` shows it
        name: String,
    },
}

pub(crate) fn run(json: bool, action: Option<SettingsAction>) -> anyhow::Result<()> {
    match action {
        None => show(json),
        Some(SettingsAction::Get { key }) => get(json, &key),
        Some(SettingsAction::Set { key, value }) => {
            let mut config = Config::load()?;
            let change = set_in(&mut config.app, &key, &value)?;
            if change.changed() {
                config.save()?;
            }
            print_change(json, &key, &change);
            Ok(())
        }
        Some(SettingsAction::Keys) => keys(json),
        Some(SettingsAction::Protect { action }) => {
            let mut config = Config::load()?;
            let outcome = protect_in(&mut config, &action)?;
            if outcome.changed {
                config.save()?;
            }
            if json {
                println!(
                    "{}",
                    serde_json::json!({ "protected": config.protected, "changed": outcome.changed })
                );
            } else {
                println!("{}", outcome.message);
            }
            Ok(())
        }
    }
}

fn show(json: bool) -> anyhow::Result<()> {
    let config = Config::load()?;
    if !json {
        match yardmaster_core::config::config_path() {
            Some(path) => println!("# {}", path.display()),
            None => println!("# no config directory known"),
        }
    }
    println!("{}", serde_json::to_string_pretty(&config)?);
    Ok(())
}

fn get(json: bool, key: &str) -> anyhow::Result<()> {
    let config = Config::load()?;
    let value = get_from(&config.app, key)?;
    if json {
        println!("{}", serde_json::json!({ "key": key, "value": value }));
    } else {
        println!("{}", display(&value));
    }
    Ok(())
}

fn keys(json: bool) -> anyhow::Result<()> {
    let config = Config::load()?;
    let rows = scalar_settings(&config.app)?;
    if json {
        let object: Map<String, Value> = rows.into_iter().collect();
        println!("{}", serde_json::to_string_pretty(&object)?);
        return Ok(());
    }
    let width = rows.iter().map(|(k, _)| k.len()).max().unwrap_or(0);
    for (key, value) in rows {
        println!("{key:<width$}  {}", display(&value));
    }
    Ok(())
}

fn print_change(json: bool, key: &str, change: &Change) {
    if json {
        println!(
            "{}",
            serde_json::json!({
                "key": key,
                "previous": change.previous,
                "value": change.value,
                "changed": change.changed(),
                "clamped": change.clamped,
            })
        );
        return;
    }
    if change.changed() {
        println!(
            "{key}: {} → {}{}",
            display(&change.previous),
            display(&change.value),
            if change.clamped {
                " (kept within its allowed range)"
            } else {
                ""
            }
        );
    } else {
        println!("{key} is already {}", display(&change.value));
    }
}

/// A setting's value as one word: strings bare, `none` for an unset option.
fn display(value: &Value) -> String {
    match value {
        Value::Null => "none".to_owned(),
        Value::String(s) => strip_control(s),
        other => other.to_string(),
    }
}

/// What `set` did to one setting.
#[derive(Debug, PartialEq)]
pub(crate) struct Change {
    pub(crate) previous: Value,
    pub(crate) value: Value,
    /// The requested value was pulled back into its allowed range.
    pub(crate) clamped: bool,
}

impl Change {
    pub(crate) fn changed(&self) -> bool {
        self.previous != self.value
    }
}

/// The settings `get` and `set` take: every one whose value is a single scalar. Lists
/// and the menu-bar layout are edited in the app.
fn scalar_settings(app: &AppSettings) -> anyhow::Result<Vec<(String, Value)>> {
    let Value::Object(map) = serde_json::to_value(app)? else {
        bail!("the settings are not an object");
    };
    Ok(map
        .into_iter()
        .filter(|(key, value)| is_scalar(key, value))
        .collect())
}

fn is_scalar(key: &str, value: &Value) -> bool {
    key != "menu_bar" && !value.is_array() && !value.is_object()
}

/// The current value of one setting.
pub(crate) fn get_from(app: &AppSettings, key: &str) -> anyhow::Result<Value> {
    let rows = scalar_settings(app)?;
    match rows.into_iter().find(|(k, _)| k == key) {
        Some((_, value)) => Ok(value),
        None => Err(unknown_key(app, key)),
    }
}

fn unknown_key(app: &AppSettings, key: &str) -> anyhow::Error {
    let known = scalar_settings(app)
        .map(|rows| rows.into_iter().map(|(k, _)| k).collect::<Vec<_>>())
        .unwrap_or_default();
    anyhow::anyhow!(
        "'{}' is not a setting this command can change; try one of: {}",
        strip_control(key),
        known.join(", ")
    )
}

/// Set one setting from the text the user typed. The value is parsed by the type the
/// setting has now (toggle, number, or text), then the whole `AppSettings` is
/// deserialised again, so a choice accepts exactly its serde names and anything else is
/// refused with serde's own list of the valid ones. Nothing is changed on an error.
pub(crate) fn set_in(app: &mut AppSettings, key: &str, raw: &str) -> anyhow::Result<Change> {
    let Value::Object(map) = serde_json::to_value(&*app)? else {
        bail!("the settings are not an object");
    };
    let Some(current) = map.get(key).filter(|v| is_scalar(key, v)).cloned() else {
        return Err(unknown_key(app, key));
    };
    let mut first_error: Option<anyhow::Error> = None;
    for candidate in candidates(&current, raw)? {
        let mut next = map.clone();
        next.insert(key.to_owned(), candidate.clone());
        match serde_json::from_value::<AppSettings>(Value::Object(next)) {
            Ok(parsed) => {
                let applied = parsed.clamped();
                let value = serde_json::to_value(&applied)?
                    .get(key)
                    .cloned()
                    .unwrap_or(candidate.clone());
                *app = applied;
                return Ok(Change {
                    previous: current,
                    clamped: value != candidate,
                    value,
                });
            }
            Err(e) if first_error.is_none() => first_error = Some(e.into()),
            Err(_) => {}
        }
    }
    Err(first_error
        .unwrap_or_else(|| anyhow::anyhow!("not a valid value"))
        .context(format!("{key}: {} is not accepted", strip_control(raw))))
}

/// The JSON values `raw` can mean for a setting that holds `current`, most likely first.
fn candidates(current: &Value, raw: &str) -> anyhow::Result<Vec<Value>> {
    let text = raw.trim();
    match current {
        Value::Bool(_) => match text.to_ascii_lowercase().as_str() {
            "true" | "on" | "yes" | "1" => Ok(vec![Value::Bool(true)]),
            "false" | "off" | "no" | "0" => Ok(vec![Value::Bool(false)]),
            _ => bail!("expects true or false (or on / off)"),
        },
        Value::Number(_) => {
            let n: u64 = text
                .parse()
                .with_context(|| format!("expects a whole number, not '{}'", strip_control(raw)))?;
            Ok(vec![Value::from(n)])
        }
        // Text, a choice, or an unset option: `none` (or nothing) means "unset" where
        // the setting can be unset, and is the text itself where it cannot.
        _ => {
            let text = Value::String(text.to_owned());
            if matches!(&text, Value::String(t) if t.is_empty() || t.eq_ignore_ascii_case("none")) {
                Ok(vec![Value::Null, text])
            } else {
                Ok(vec![text])
            }
        }
    }
}

/// What `protect add|remove` did.
pub(crate) struct Protected {
    pub(crate) changed: bool,
    pub(crate) message: String,
}

/// Edit the extra protected names. Names are kept trimmed and lowercase (matching is
/// case-insensitive substring), once each.
pub(crate) fn protect_in(config: &mut Config, action: &ProtectAction) -> anyhow::Result<Protected> {
    match action {
        ProtectAction::Add { name } => {
            let name = clean_name(name)?;
            if config
                .protected
                .iter()
                .any(|p| p.eq_ignore_ascii_case(&name))
            {
                return Ok(Protected {
                    changed: false,
                    message: format!("'{name}' is already protected"),
                });
            }
            config.protected.push(name.clone());
            Ok(Protected {
                changed: true,
                message: format!("Protected '{name}': processes with it in their name are refused unless --allow-protected"),
            })
        }
        ProtectAction::Remove { name } => {
            let name = clean_name(name)?;
            let before = config.protected.len();
            config.protected.retain(|p| !p.eq_ignore_ascii_case(&name));
            if config.protected.len() == before {
                return Ok(Protected {
                    changed: false,
                    message: format!(
                        "'{name}' is not in your protected names (built-in ones stay)"
                    ),
                });
            }
            Ok(Protected {
                changed: true,
                message: format!("No longer protecting '{name}' (built-in names stay protected)"),
            })
        }
    }
}

fn clean_name(name: &str) -> anyhow::Result<String> {
    let name = strip_control(name).trim().to_ascii_lowercase();
    if name.is_empty() {
        bail!("give a process name");
    }
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use yardmaster_core::config::{ClaudeLimitsSource, KeychainAccess, Theme};

    fn set(app: &mut AppSettings, key: &str, value: &str) -> anyhow::Result<Change> {
        set_in(app, key, value)
    }

    #[test]
    fn sets_a_choice_by_its_serde_name() {
        let mut app = AppSettings::default();
        let change = set(&mut app, "theme", "dark").unwrap();
        assert_eq!(app.theme, Theme::Dark);
        assert!(change.changed());
        assert_eq!(change.value, Value::from("dark"));
        set(&mut app, "keychain_access", "on_click").unwrap();
        assert_eq!(app.keychain_access, KeychainAccess::OnClick);
        set(&mut app, "claude_limits_source", "oauth").unwrap();
        assert_eq!(app.claude_limits_source, ClaudeLimitsSource::Oauth);
    }

    #[test]
    fn a_wrong_choice_is_refused_with_the_valid_ones_and_changes_nothing() {
        let mut app = AppSettings::default();
        let before = app.clone();
        let err = format!("{:#}", set(&mut app, "theme", "purple").unwrap_err());
        assert!(err.contains("purple"), "{err}");
        assert!(err.contains("expected one of"), "{err}");
        assert_eq!(app, before);
    }

    #[test]
    fn toggles_numbers_and_options() {
        let mut app = AppSettings::default();
        set(&mut app, "codex_resets", "on").unwrap();
        assert!(app.codex_resets);
        set(&mut app, "codex_resets", "false").unwrap();
        assert!(!app.codex_resets);
        assert!(set(&mut app, "codex_resets", "maybe").is_err());
        set(&mut app, "window_width", "480").unwrap();
        assert_eq!(app.window_width, 480);
        assert!(set(&mut app, "window_width", "wide").is_err());
        set(&mut app, "claude_config_dir", "/work/claude").unwrap();
        assert_eq!(app.claude_config_dir.as_deref(), Some("/work/claude"));
        let cleared = set(&mut app, "claude_config_dir", "none").unwrap();
        assert_eq!(app.claude_config_dir, None);
        assert_eq!(cleared.value, Value::Null);
        set(&mut app, "shortcut", "none").unwrap();
        assert_eq!(app.shortcut, None);
    }

    #[test]
    fn a_number_is_pulled_into_its_range() {
        let mut app = AppSettings::default();
        let change = set(&mut app, "window_width", "5").unwrap();
        assert!(change.clamped);
        assert_eq!(
            app.window_width,
            *yardmaster_core::config::WINDOW_WIDTH_RANGE.start()
        );
    }

    #[test]
    fn lists_and_unknown_keys_are_not_settable() {
        let mut app = AppSettings::default();
        for key in ["menu_bar", "limits_order", "skills_hidden_agents", "nope"] {
            let err = set(&mut app, key, "x").unwrap_err().to_string();
            assert!(
                err.contains("not a setting this command can change"),
                "{err}"
            );
        }
        assert!(get_from(&app, "limits_hidden").is_err());
    }

    #[test]
    fn get_reads_the_current_value() {
        let app = AppSettings::default();
        assert_eq!(get_from(&app, "theme").unwrap(), Value::from("system"));
        assert_eq!(display(&Value::Null), "none");
        assert_eq!(display(&Value::from("a\u{1b}[31mb")), "a[31mb");
    }

    #[test]
    fn every_scalar_setting_round_trips_through_set() {
        let app = AppSettings::default();
        for (key, value) in scalar_settings(&app).unwrap() {
            let text = display(&value);
            let mut copy = app.clone();
            let change =
                set_in(&mut copy, &key, &text).unwrap_or_else(|e| panic!("{key} = {text}: {e:#}"));
            assert!(!change.changed(), "{key}");
            assert_eq!(copy, app, "{key}");
        }
    }

    #[test]
    fn protect_adds_and_removes_names_once() {
        let mut config = Config::default();
        let add = ProtectAction::Add {
            name: "  My-Daemon ".into(),
        };
        assert!(protect_in(&mut config, &add).unwrap().changed);
        assert_eq!(config.protected, ["my-daemon"]);
        assert!(!protect_in(&mut config, &add).unwrap().changed);
        assert!(protect_in(&mut config, &ProtectAction::Add { name: "  ".into() }).is_err());
        let remove = ProtectAction::Remove {
            name: "MY-DAEMON".into(),
        };
        assert!(protect_in(&mut config, &remove).unwrap().changed);
        assert_eq!(config.protected, Vec::<String>::new());
        assert!(!protect_in(&mut config, &remove).unwrap().changed);
    }

    #[test]
    fn a_change_survives_save_and_load() {
        let dir = std::env::temp_dir().join(format!("ym-cli-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("config.json");
        let mut config = Config::default();
        set_in(&mut config.app, "theme", "light").unwrap();
        protect_in(
            &mut config,
            &ProtectAction::Add {
                name: "x-db".into(),
            },
        )
        .unwrap();
        config.save_to(&path).unwrap();
        let loaded = Config::load_from(&path).unwrap();
        assert_eq!(loaded.app.theme, Theme::Light);
        assert_eq!(loaded.protected, ["x-db"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
