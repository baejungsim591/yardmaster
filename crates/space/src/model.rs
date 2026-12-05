//! The shapes of Reclaim's dev-data catalog and of a scan's result.
//!
//! A [`Target`] is one kind of thing development leaves on disk (the npm cache, Xcode's
//! DerivedData, Android virtual devices). The catalog resolves each target's folders
//! for this machine; a scan splits them into [`Item`]s (the unit a user picks and the
//! Trash receives) and measures each one.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::env::Env;

/// How safe an item is to move to the Trash, decided in Rust per target (and per item
/// where a target holds both kinds).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Class {
    /// Re-created on demand and holds nothing the user made: a download cache, build
    /// data. Quick clean and auto clean take these.
    Safe,
    /// Costly or impossible to get back (an archive, a virtual device, a model, a
    /// worktree): only on an explicit choice, item by item.
    Review,
    /// Its owner keeps track of it (a registered simulator, an SDK package, a VM
    /// disk): Yardmaster shows it and hands off, and never moves it.
    Elsewhere,
}

impl Class {
    /// `Safe to remove`, `Review first`, `Clean up elsewhere`.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Safe => "Safe to remove",
            Self::Review => "Review first",
            Self::Elsewhere => "Clean up elsewhere",
        }
    }
}

/// Where a target sits in Reclaim's list. The order here is the order of the groups.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    /// Sessions, leftovers, and worktrees of AI coding agents (`yardmaster-agents`).
    AgentData,
    /// Xcode, its simulators, and device support files.
    Xcode,
    /// The Android SDK, emulators, and Gradle.
    Android,
    /// Package managers' download caches.
    PackageCaches,
    /// Installed language toolchains (rustup, Node version managers, pyenv).
    Toolchains,
    /// Browsers downloaded by test frameworks.
    TestBrowsers,
    /// Editor and IDE caches.
    Editors,
    /// Local AI models.
    LocalAi,
    /// Container and VM disks.
    Containers,
    /// Build output inside projects.
    Projects,
    /// Old installers and large files in Downloads (opt-in).
    Downloads,
    /// Other applications' caches.
    AppCaches,
}

impl Group {
    /// Every group, in list order.
    pub const ALL: [Self; 12] = [
        Self::AgentData,
        Self::Xcode,
        Self::Android,
        Self::PackageCaches,
        Self::Toolchains,
        Self::TestBrowsers,
        Self::Editors,
        Self::LocalAi,
        Self::Containers,
        Self::Projects,
        Self::Downloads,
        Self::AppCaches,
    ];

    /// The section label: `Xcode and simulators`, `Package caches`, …
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::AgentData => "AI agent data",
            Self::Xcode => "Xcode and simulators",
            Self::Android => "Android and Gradle",
            Self::PackageCaches => "Package caches",
            Self::Toolchains => "Toolchains",
            Self::TestBrowsers => "Test browsers",
            Self::Editors => "Editors and IDEs",
            Self::LocalAi => "Local AI models",
            Self::Containers => "Containers and VMs",
            Self::Projects => "Project build output",
            Self::Downloads => "Downloads",
            Self::AppCaches => "Other app caches",
        }
    }
}

/// How a target's folders become items.
#[derive(Debug, Clone, Copy)]
pub enum Unit {
    /// Each folder is one item.
    Whole,
    /// Each direct child of each folder (file or folder) is one item. `only` keeps the
    /// children it returns `true` for; `label` names an item from its path.
    Children {
        /// Which children count; [`any_child`] keeps all but hidden ones.
        only: fn(&Path) -> bool,
        /// The item's name in the list; [`file_name`] uses the child's own name.
        label: fn(&Path) -> String,
    },
    /// The target lists its items itself (several paths per item, names read from a
    /// file next to them). Called once per existing folder.
    Custom(fn(&Path, &Env) -> Vec<ItemSpec>),
}

/// One item before it is measured: the paths that go together and the item's name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemSpec {
    /// The paths that move together, the main one first (an AVD is `x.avd` + `x.ini`).
    pub paths: Vec<PathBuf>,
    /// The name in the list.
    pub label: String,
    /// Set when this item is never offered, with the reason ("The default toolchain").
    pub keep: Option<String>,
    /// A stricter class than the target's for this one item (the newest device
    /// support folder of a safe target is `Review`). An item is never looser than its
    /// target: see [`ItemSpec::class_in`].
    pub class: Option<Class>,
    /// Why this item is what it is, one short phrase for its row ("Older than iOS
    /// 18.2", "Comes back with `pnpm install`").
    pub note: Option<String>,
    /// A process name that means this one item's own app is running (an Electron app's
    /// folder name, `Slack`), matched like [`Target::owners`]; while it runs, the item
    /// does not move.
    pub owner: Option<String>,
}

impl ItemSpec {
    /// The item's class inside `target`: the stricter of the target's class and its
    /// own (`Safe` < `Review` < `Elsewhere`).
    #[must_use]
    pub fn class_in(&self, target: &Target) -> Class {
        self.class.map_or(target.class, |c| c.max(target.class))
    }

    /// An item of one path.
    #[must_use]
    pub fn one(path: PathBuf, label: impl Into<String>) -> Self {
        Self {
            paths: vec![path],
            label: label.into(),
            keep: None,
            class: None,
            note: None,
            owner: None,
        }
    }
}

/// Keeps every child whose name does not start with a dot.
#[must_use]
pub fn any_child(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| !n.starts_with('.'))
}

/// The child's own file name.
#[must_use]
pub fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Where to clean up a target Yardmaster does not move itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Handoff {
    /// The owner's own command, for the user to run (`xcrun simctl delete unavailable`).
    pub command: Option<&'static str>,
    /// The app that manages it (`Xcode`, `Android Studio`, `Docker Desktop`).
    pub app: Option<&'static str>,
    /// One sentence on how to do it there.
    pub how: &'static str,
}

/// One kind of dev data, resolved for this machine.
#[derive(Debug, Clone)]
pub struct Target {
    /// Stable id, kebab case: `npm-cache`, `xcode-derived-data`. Used in settings,
    /// history, and the CLI; never renamed once shipped.
    pub id: &'static str,
    /// Where it sits in the list.
    pub group: Group,
    /// Name in the list: `npm cache`, `Xcode build data (DerivedData)`.
    pub name: &'static str,
    /// What it is, one or two plain sentences.
    pub about: &'static str,
    /// What happens when it goes and how it comes back, one or two plain sentences.
    pub after: &'static str,
    /// The class of its items, unless an item is kept or the scan decides otherwise.
    pub class: Class,
    /// How its folders become items.
    pub unit: Unit,
    /// Its folders on this machine (existing or not; the scan skips missing ones).
    /// Every item path must lie inside one of these.
    pub paths: Vec<PathBuf>,
    /// Process names that mean its owner is running (`Xcode`, `qemu-system-aarch64`),
    /// matched case-insensitively against the process name. While one runs, nothing of
    /// the target moves.
    pub owners: &'static [&'static str],
    /// For [`Class::Elsewhere`] targets: where to clean it up.
    pub handoff: Option<Handoff>,
}

/// Sizes of one item, from one walk.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Measure {
    /// Bytes allocated on disk (blocks, not apparent length, on Unix), hard links once.
    pub bytes: u64,
    /// Bytes that moving the item out would free once the Trash is emptied: files whose
    /// every hard link is inside the item. APFS clones are not detected.
    pub frees: u64,
    /// Files counted.
    pub files: u64,
    /// Newest modification time of anything inside, Unix ms; `None` when nothing was
    /// readable.
    pub newest_ms: Option<u64>,
    /// Folders that could not be read (permissions); their contents are not counted.
    pub unreadable: u64,
}

impl Measure {
    /// Adds another measure (sizes, files, newest).
    pub fn add(&mut self, other: &Self) {
        self.bytes += other.bytes;
        self.frees += other.frees;
        self.files += other.files;
        self.unreadable += other.unreadable;
        self.newest_ms = match (self.newest_ms, other.newest_ms) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        };
    }
}

/// One measured item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    /// The paths that move together, the main one first.
    pub paths: Vec<PathBuf>,
    /// The name in the list.
    pub label: String,
    /// Its class (the target's, unless the scan decided otherwise).
    pub class: Class,
    /// Set when the item is never offered, with the reason.
    pub keep: Option<String>,
    /// Why this item is what it is, one short phrase for its row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Its sizes.
    pub measure: Measure,
}

/// One target after a scan: what it is and what was found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TargetReport {
    /// The target's id.
    pub id: &'static str,
    /// Its group.
    pub group: Group,
    /// Its name.
    pub name: &'static str,
    /// What it is.
    pub about: &'static str,
    /// What happens when it goes.
    pub after: &'static str,
    /// Its class.
    pub class: Class,
    /// Where to clean it up when Yardmaster does not.
    pub handoff: Option<Handoff>,
    /// The folders that exist on this machine.
    pub roots: Vec<PathBuf>,
    /// Its items, largest first.
    pub items: Vec<Item>,
    /// The items' measures added up.
    pub total: Measure,
}

/// The volume holding the home folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Disk {
    /// Volume name (`Macintosh HD`), or the mount point when it has none.
    pub name: String,
    /// Where it is mounted.
    pub mount: PathBuf,
    /// Capacity in bytes.
    pub total: u64,
    /// Bytes free for the user.
    pub available: u64,
}

/// The result of one scan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SpaceReport {
    /// When the scan started, Unix ms.
    pub measured_at_ms: u64,
    /// How long it took, ms.
    pub took_ms: u64,
    /// The volume holding the home folder, when the OS reports it.
    pub disk: Option<Disk>,
    /// Targets found on this machine (at least one existing folder), in catalog order.
    pub targets: Vec<TargetReport>,
}

impl SpaceReport {
    /// Bytes of every item of `class` that is not kept.
    #[must_use]
    pub fn bytes_of(&self, class: Class) -> u64 {
        self.targets
            .iter()
            .flat_map(|t| &t.items)
            .filter(|i| i.class == class && i.keep.is_none())
            .map(|i| i.measure.bytes)
            .sum()
    }

    /// Bytes of everything measured.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.targets.iter().map(|t| t.total.bytes).sum()
    }
}
