//! Reading and writing git configuration, at the level that owns it.
//!
//! Both the signing settings and the ssh settings are layered the same way: an app-level
//! default that every repository inherits, and a per-repository override. That layering is
//! git's own, which is what makes the command line agree with Coral, and it lives here rather
//! than in either of the modules that use it.

use std::path::Path;

use crate::error::CoralError;
use crate::process::{GitCommand, GitRunner};
use crate::repo::RepoLocation;

/// Where the app-level defaults live.
///
/// `None` is the user's own git configuration, which is what the application uses: putting
/// them there means the command line sees the same settings rather than a private store git
/// would ignore. A path is how the tests stay off the machine they run on.
#[derive(Clone, Copy, Debug, Default)]
pub struct AppConfig<'a>(pub Option<&'a Path>);

/// Which configuration a read or write applies to.
#[derive(Clone, Copy, Debug)]
pub enum Scope<'a> {
    /// Every level merged, which is what git will actually do.
    Effective(AppConfig<'a>),
    /// The app-level defaults alone.
    App(AppConfig<'a>),
    /// This repository alone.
    Repository,
}

impl Scope<'_> {
    pub(crate) fn flags(self) -> Vec<String> {
        match self {
            // Merged, which is what `git config --get` reports on its own.
            Self::Effective(_) => Vec::new(),
            Self::App(_) => vec!["--global".to_owned()],
            Self::Repository => vec!["--local".to_owned()],
        }
    }

    fn named(self) -> &'static str {
        match self {
            Self::Effective(_) => "git's configuration",
            Self::App(_) => "your own git configuration",
            Self::Repository => "this repository's configuration",
        }
    }

    /// Substitutes the app-level file for the user's own.
    ///
    /// `GIT_CONFIG_GLOBAL` rather than `--file`, because the file has to sit at the level it
    /// stands for: `--file` reads that file alone, which would report an app-level value as
    /// the effective one even where the repository overrides it. Substituting the global keeps
    /// the layering git already has. The system file goes with it, or the machine's own
    /// settings would leak into what is meant to be an isolated one.
    pub(crate) fn env(self) -> Option<[(&'static str, String); 2]> {
        let path = match self {
            Self::Effective(AppConfig(path)) | Self::App(AppConfig(path)) => path?,
            Self::Repository => return None,
        };
        Some([
            ("GIT_CONFIG_GLOBAL", path.display().to_string()),
            ("GIT_CONFIG_NOSYSTEM", "1".to_owned()),
        ])
    }
}

/// A boolean as git reads one: `true`, `yes`, `on` and `1`, in any case.
/// <https://git-scm.com/docs/git-config#Documentation/git-config.txt-boolean>
pub(crate) fn truthy(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "true" | "yes" | "on" | "1"
    )
}

/// Reads one key as git run in `dir` sees it, or `None` when it is not set at that level.
///
/// `dir` need not be a repository for the app level, which `--global` reads alone.
pub(crate) async fn get_in(
    runner: &GitRunner,
    dir: &Path,
    scope: Scope<'_>,
    key: &str,
) -> Result<Option<String>, CoralError> {
    let cmd = reader(dir, scope, true).args(["--get", key]);
    match runner.output(cmd).await {
        Ok(out) => Ok(Some(String::from_utf8_lossy(&out.stdout).trim().to_owned())),
        // 1 is "no such key". 128 is a missing file, which a global config that has never
        // been written is; neither is a failure.
        Err(CoralError::GitExit { code: 1 | 128, .. }) => Ok(None),
        Err(e) => Err(e),
    }
}

/// `gpg.program` is the older name of `gpg.openpgp.program`, and git reads the two as one
/// setting, running whichever it reads last. See `git_gpg_config` in git's gpg-interface.c.
pub(crate) const OPENPGP_PROGRAM: &str = r"^gpg\.(openpgp\.)?program$";

// A key as git weighs it against others: either name of the openpgp program is that setting.
fn setting_of(listed: &str) -> &str {
    if listed == "gpg.program" {
        "gpg.openpgp.program"
    } else {
        listed
    }
}

// How git is asked for every entry of the setting `key` is, the one it uses last: both names
// of the openpgp program, or a set under one name went unseen under the other.
fn asking_for(key: &str) -> [&str; 2] {
    if setting_of(&listed_as(key)) == "gpg.openpgp.program" {
        ["--get-regexp", OPENPGP_PROGRAM]
    } else {
        ["--get", key]
    }
}

// The first field of the last entry `-z` output with one field ahead of each value gives, which
// is where git reads the value it uses.
fn last_field(stdout: &[u8]) -> String {
    let fields: Vec<&[u8]> = stdout.split(|b| *b == 0).collect();
    let (entries, _) = fields.as_chunks::<2>();
    entries
        .last()
        .map(|[field, _]| String::from_utf8_lossy(field).into_owned())
        .unwrap_or_default()
}

// The file and value of every entry of `key` at a level, with or without the files it includes.
async fn origins(
    runner: &GitRunner,
    dir: &Path,
    scope: Scope<'_>,
    key: &str,
    includes: bool,
) -> Result<Vec<(String, String)>, CoralError> {
    let cmd = reader(dir, scope, includes).args(["--show-origin", "-z", "--get-all", key]);
    match runner.output(cmd).await {
        Ok(out) => {
            let fields: Vec<&[u8]> = out.stdout.split(|b| *b == 0).collect();
            let (entries, _) = fields.as_chunks::<2>();
            Ok(entries
                .iter()
                .map(|[origin, value]| {
                    let origin = String::from_utf8_lossy(origin);
                    let origin = origin.strip_prefix("file:").unwrap_or(&origin).to_owned();
                    (origin, String::from_utf8_lossy(value).into_owned())
                })
                .collect())
        }
        Err(CoralError::GitExit { code: 1 | 128, .. }) => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

// The file git reads one key's value at a level from, with or without the files it includes.
async fn origin_in(
    runner: &GitRunner,
    dir: &Path,
    scope: Scope<'_>,
    key: &str,
    includes: bool,
) -> Result<Option<String>, CoralError> {
    let cmd = reader(dir, scope, includes)
        .args(["--show-origin", "-z"])
        .args(asking_for(key));
    match runner.output(cmd).await {
        Ok(out) => {
            let origin = last_field(&out.stdout);
            Ok(Some(
                origin.strip_prefix("file:").unwrap_or(&origin).to_owned(),
            ))
        }
        Err(CoralError::GitExit { code: 1 | 128, .. }) => Ok(None),
        Err(e) => Err(e),
    }
}

fn reader(dir: &Path, scope: Scope<'_>, includes: bool) -> GitCommand {
    // The app level is every repository's, so it is read where there is none: git weighs an
    // `includeIf "gitdir:..."` against the directory it runs in, and in the repository open it
    // took that one repository's settings for everyone's, which a save then wrote for all.
    let nowhere = std::env::temp_dir();
    let (dir, ceiling) = match scope {
        Scope::App(_) => (nowhere.as_path(), nowhere.parent()),
        _ => (dir, None),
    };
    let mut cmd = GitCommand::read("config", dir)
        .arg("config")
        .args(scope.flags());
    // A level read alone skips the files it includes unless asked, and git reads them: signing
    // turned on in an included file read as off, and a save wrote `false` after the include.
    // <https://git-scm.com/docs/git-config#Documentation/git-config.txt---no-includes>
    if !matches!(scope, Scope::Effective(_)) {
        cmd = cmd.arg(if includes {
            "--includes"
        } else {
            "--no-includes"
        });
    }
    if let Some(above) = ceiling {
        cmd = cmd.env("GIT_CEILING_DIRECTORIES", above.display().to_string());
    }
    for (name, value) in scope.env().into_iter().flatten() {
        cmd = cmd.env(name, value);
    }
    cmd
}

fn refused(detail: String) -> CoralError {
    CoralError::Refused {
        label: "save",
        detail,
    }
}

// One entry of a level's own file, where git read it.
struct Entry {
    origin: std::path::PathBuf,
    key: String,
    value: String,
}

// The level's own file in the order git reads it, includes as entries.
async fn own_entries(
    runner: &GitRunner,
    dir: &Path,
    scope: Scope<'_>,
) -> Result<Vec<Entry>, CoralError> {
    let cmd = reader(dir, scope, false).args(["--list", "--show-origin", "-z"]);
    listed(runner, dir, cmd).await
}

// The entries of one file alone, includes as entries.
async fn file_entries(
    runner: &GitRunner,
    dir: &Path,
    file: &Path,
) -> Result<Vec<Entry>, CoralError> {
    let cmd = GitCommand::read("config", dir)
        .args(["config", "--no-includes", "--file"])
        .arg(file)
        .args(["--list", "--show-origin", "-z"]);
    listed(runner, dir, cmd).await
}

async fn listed(runner: &GitRunner, dir: &Path, cmd: GitCommand) -> Result<Vec<Entry>, CoralError> {
    let out = match runner.output(cmd).await {
        Ok(out) => out.stdout,
        Err(CoralError::GitExit { code: 1 | 128, .. }) => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let fields: Vec<&[u8]> = out.split(|b| *b == 0).collect();
    let (pairs, _) = fields.as_chunks::<2>();
    Ok(pairs
        .iter()
        .map(|[origin, entry]| {
            let origin = String::from_utf8_lossy(origin);
            let entry = String::from_utf8_lossy(entry);
            let (key, value) = entry.split_once('\n').unwrap_or((&entry, ""));
            Entry {
                // `--local` names `.git/config` from where git ran.
                origin: dir.join(origin.strip_prefix("file:").unwrap_or(&origin)),
                key: key.to_owned(),
                value: value.to_owned(),
            }
        })
        .collect())
}

// The file of an include at a level ahead of where a change to `key` lands, and which sets it.
async fn shadowed(
    runner: &GitRunner,
    dir: &Path,
    scope: Scope<'_>,
    key: &str,
    clears: bool,
) -> Result<Option<String>, CoralError> {
    let entries = own_entries(runner, dir, scope).await?;
    let name = listed_as(key);
    let lands = if asked_in_turn(key) {
        // Every helper is asked in turn, so an included one is hidden only by an empty entry
        // after it, git's reset of the list, and brought back only when that goes, as it does
        // with the whole list. See gitcredentials(7), "Custom helpers".
        let reset = entries
            .iter()
            .rposition(|e| e.key == name && e.value.is_empty());
        let Some(reset) = reset.filter(|_| clears) else {
            return Ok(None);
        };
        reset
    } else if clears {
        // Cleared, the value it was ahead of is git's again, whichever name it was under.
        let own = entries
            .iter()
            .rposition(|e| setting_of(&e.key) == setting_of(&name));
        let Some(own) = own else { return Ok(None) };
        own
    } else if entries.iter().any(|e| e.key == name) {
        // Replaced where it stands, ahead of or after whatever it was ahead of or after.
        return Ok(None);
    } else {
        landing(runner, dir, &entries, key).await?
    };
    for entry in entries[..lands].iter().filter(|e| includes(&e.key)) {
        if let Some(file) = setting(runner, dir, included(entry), &name).await? {
            return Ok(Some(file.display().to_string()));
        }
    }
    Ok(None)
}

// Where git adds `key`, new to the level: to the last section of its name, or a new one at the
// end. A section with only a comment in it lists nothing, so the place is read off a copy git
// has added it to.
async fn landing(
    runner: &GitRunner,
    dir: &Path,
    entries: &[Entry],
    key: &str,
) -> Result<usize, CoralError> {
    let Some(own) = entries.first().map(|e| &e.origin) else {
        return Ok(0);
    };
    let scratch = tempfile::tempdir()?;
    let copy = scratch.path().join("config");
    tokio::fs::copy(own, &copy).await?;
    let add = GitCommand::read("config", dir)
        .args(["config", "--file"])
        .arg(&copy)
        .args(["--replace-all", key, "-"]);
    runner.output(add).await?;
    let name = listed_as(key);
    Ok(file_entries(runner, dir, &copy)
        .await?
        .iter()
        .position(|e| e.key == name)
        .unwrap_or(entries.len()))
}

// The file under `file` that sets `name`, through every include git follows from it, whatever
// its condition: a condition is about where git runs, and the level it is in is read in more
// places than the one open. git follows ten deep. See git-config(1), "Includes".
async fn setting(
    runner: &GitRunner,
    dir: &Path,
    file: std::path::PathBuf,
    name: &str,
) -> Result<Option<std::path::PathBuf>, CoralError> {
    let mut pending = vec![(file, 0)];
    let mut seen = std::collections::HashSet::new();
    while let Some((file, depth)) = pending.pop() {
        if !seen.insert(file.clone()) {
            continue;
        }
        let entries = file_entries(runner, dir, &file).await?;
        if entries
            .iter()
            .any(|e| setting_of(&e.key) == setting_of(name))
        {
            return Ok(Some(file));
        }
        if depth < 10 {
            let deeper = entries.iter().filter(|e| includes(&e.key));
            pending.extend(deeper.map(|e| (included(e), depth + 1)));
        }
    }
    Ok(None)
}

// The user's other file at the app level, which git reads ahead of `~/.gitconfig` and `--global`
// leaves out once that exists: `$XDG_CONFIG_HOME/git/config`. Absent where the app level is a
// file of the app's, where `GIT_CONFIG_GLOBAL` names the one file git reads, and where there is
// no `~/.gitconfig`, as `--global` then reads and writes this one. See git-config(1), "FILES".
fn read_ahead_of_own(scope: Scope<'_>) -> Option<std::path::PathBuf> {
    if !matches!(scope, Scope::App(AppConfig(None)))
        || std::env::var_os("GIT_CONFIG_GLOBAL").is_some()
    {
        return None;
    }
    let home = dirs::home_dir()?;
    if !home.join(".gitconfig").exists() {
        return None;
    }
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|named| !named.is_empty())
        .map_or_else(|| home.join(".config"), std::path::PathBuf::from);
    let file = config.join("git").join("config");
    // `~/.gitconfig` a link to it is one file under two names, and nothing is ahead of itself:
    // every clear there was refused as set ahead of the file it was made in.
    let same = |a: &Path, b: &Path| matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b);
    (file.exists() && !same(&file, &home.join(".gitconfig"))).then_some(file)
}

// The file under that one which sets `key`, through any include, when a change here would take
// its place or bring it back: written new or cleared, as with an include ahead. One the level's
// own file sets has its place already. A helper there is asked ahead of the own ones whatever
// is saved, as an included one is.
async fn set_ahead_of_own(
    runner: &GitRunner,
    dir: &Path,
    scope: Scope<'_>,
    key: &str,
    clears: bool,
) -> Result<Option<std::path::PathBuf>, CoralError> {
    let Some(ahead) = read_ahead_of_own(scope) else {
        return Ok(None);
    };
    let name = listed_as(key);
    if asked_in_turn(key)
        || !clears
            && own_entries(runner, dir, scope)
                .await?
                .iter()
                .any(|e| setting_of(&e.key) == setting_of(&name))
    {
        return Ok(None);
    }
    setting(runner, dir, ahead, &name).await
}

// Whether git reads `key` here from the working tree's own file, which it reads over the
// repository's once `extensions.worktreeConfig` is on. See git-config(1), "--worktree".
async fn worktree_s_own(runner: &GitRunner, dir: &Path, key: &str) -> Result<bool, CoralError> {
    let cmd = GitCommand::read("config", dir)
        .args(["config", "--show-scope", "-z"])
        .args(asking_for(key));
    match runner.output(cmd).await {
        Ok(out) => Ok(last_field(&out.stdout) == "worktree"),
        Err(CoralError::GitExit { code: 1, .. }) => Ok(false),
        Err(e) => Err(e),
    }
}

// A key as `--list` gives it: section and name in lower case, a subsection as written.
fn listed_as(key: &str) -> String {
    match (key.split_once('.'), key.rsplit_once('.')) {
        (Some((section, _)), Some((head, name))) if head.len() > section.len() => format!(
            "{}{}.{}",
            section.to_ascii_lowercase(),
            &head[section.len()..],
            name.to_ascii_lowercase()
        ),
        _ => key.to_ascii_lowercase(),
    }
}

// A key git reads as a list, asking every entry in turn, rather than taking its last value.
// See gitcredentials(7), "Custom helpers".
fn asked_in_turn(key: &str) -> bool {
    key == "credential.helper"
}

// `include.path`, or `includeIf.<condition>.path`. See git-config(1), "Includes".
fn includes(key: &str) -> bool {
    key == "include.path"
        || key
            .strip_prefix("includeif.")
            .and_then(|rest| rest.rsplit_once('.'))
            .is_some_and(|(_, name)| name == "path")
}

// Where an include points: `~/` is the home folder, and a relative path is the including
// file's neighbour.
fn included(entry: &Entry) -> std::path::PathBuf {
    if let Some(rest) = entry.value.strip_prefix("~/") {
        return dirs::home_dir().unwrap_or_default().join(rest);
    }
    let named = Path::new(&entry.value);
    match entry.origin.parent() {
        Some(beside) if named.is_relative() => beside.join(named),
        _ => named.to_path_buf(),
    }
}

impl RepoLocation {
    /// Reads one key, or `None` when it is not set at that level.
    pub(crate) async fn config_get(
        &self,
        runner: &GitRunner,
        scope: Scope<'_>,
        key: &str,
    ) -> Result<Option<String>, CoralError> {
        get_in(runner, self.display_path(), scope, key).await
    }

    /// `key` as the level's own file sets it, not a file it includes.
    pub(crate) async fn config_get_own(
        &self,
        runner: &GitRunner,
        scope: Scope<'_>,
        key: &str,
    ) -> Result<Option<String>, CoralError> {
        let cmd = reader(self.display_path(), scope, false).args(["--get", key]);
        match runner.output(cmd).await {
            Ok(out) => Ok(Some(String::from_utf8_lossy(&out.stdout).trim().to_owned())),
            Err(CoralError::GitExit { code: 1 | 128, .. }) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Whether the level's own files set `key` under that name, not only a file one includes:
    /// for a repository, the working tree's own `config.worktree` too.
    pub(crate) async fn config_sets(
        &self,
        runner: &GitRunner,
        scope: Scope<'_>,
        key: &str,
    ) -> Result<bool, CoralError> {
        if matches!(scope, Scope::Repository) && self.config_worktree_sets(runner, key).await? {
            return Ok(true);
        }
        let cmd = reader(self.display_path(), scope, false).args(["--get", key]);
        match runner.output(cmd).await {
            Ok(_) => Ok(true),
            Err(CoralError::GitExit { code: 1 | 128, .. }) => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// Refuses unless the entry of `key` git reads last at the level is still the one a form
    /// `shown`, and the level's own file lists it: emptied at the level, an included one stays
    /// and is asked, and one a terminal added since was never shown to be emptied. An included
    /// one before the own last was asked already.
    pub(crate) async fn last_entry_is_own(
        &self,
        runner: &GitRunner,
        scope: Scope<'_>,
        key: &str,
        shown: Option<&str>,
    ) -> Result<(), CoralError> {
        let dir = self.display_path();
        let own = origins(runner, dir, scope, key, false).await?;
        let read = origins(runner, dir, scope, key, true).await?;
        let Some((file, value)) = read.last().filter(|(_, value)| !value.is_empty()) else {
            return Ok(());
        };
        if shown != Some(value.as_str()) {
            return Err(refused(format!(
                "{key} has changed since this was read: git asks {value} last now. Read it \
                 again before emptying it"
            )));
        }
        if own.iter().any(|(origin, _)| origin == file) {
            return Ok(());
        }
        Err(refused(format!(
            "{key} is also listed in {file}, which {} includes; emptied here, git would go on \
             asking that one. Change it there",
            scope.named()
        )))
    }

    /// This repository's own `key` as git reads it here: the working tree's `config.worktree`
    /// over the repository's file, which `--local` alone skips.
    pub(crate) async fn config_get_here(
        &self,
        runner: &GitRunner,
        key: &str,
    ) -> Result<Option<String>, CoralError> {
        if !self.config_worktree_sets(runner, key).await? {
            return self.config_get(runner, Scope::Repository, key).await;
        }
        let cmd = GitCommand::read("config", self.display_path()).args([
            "config",
            "--worktree",
            "--includes",
            "--get",
            key,
        ]);
        let out = runner.output(cmd).await?;
        Ok(Some(String::from_utf8_lossy(&out.stdout).trim().to_owned()))
    }

    /// Whether git reads `key` here from the working tree's own `config.worktree`, over the
    /// repository's file a save writes.
    pub(crate) async fn config_worktree_sets(
        &self,
        runner: &GitRunner,
        key: &str,
    ) -> Result<bool, CoralError> {
        worktree_s_own(runner, self.display_path(), key).await
    }

    /// The last key at a level matching `pattern`, with its value: of two names git reads as
    /// one setting, the one it reads later wins.
    pub(crate) async fn config_last(
        &self,
        runner: &GitRunner,
        scope: Scope<'_>,
        pattern: &str,
    ) -> Result<Option<(String, String)>, CoralError> {
        let cmd = reader(self.display_path(), scope, true).args(["-z", "--get-regexp", pattern]);
        match runner.output(cmd).await {
            Ok(out) => Ok(out
                .stdout
                .split(|b| *b == 0)
                .rfind(|entry| !entry.is_empty())
                .map(|entry| {
                    let entry = String::from_utf8_lossy(entry);
                    let (key, value) = entry.split_once('\n').unwrap_or((&entry, ""));
                    (key.to_owned(), value.trim().to_owned())
                })),
            Err(CoralError::GitExit { code: 1 | 128, .. }) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Writes one key, or unsets it when the value is `None`.
    pub(crate) async fn config_put(
        &self,
        runner: &GitRunner,
        scope: Scope<'_>,
        key: &str,
        value: Option<&str>,
    ) -> Result<(), CoralError> {
        let base = self.writer(scope);
        // Every value at the level: git refuses a plain set over a key given twice, with the
        // same exit 5 an unset of nothing gives, and the old values went on being read.
        let Some(value) = value else {
            return match runner.output(base.args(["--unset-all", key])).await {
                // 5 is "nothing was set", which for an unset is the state that was asked for.
                Ok(_) | Err(CoralError::GitExit { code: 5, .. }) => Ok(()),
                Err(e) => Err(e),
            };
        };
        runner
            .output(base.args(["--replace-all", key, value]))
            .await
            .map(|_| ())
    }

    /// Writes each key that changes, as [`Self::config_put`] does, once none of them is read
    /// from a file the level includes.
    pub(crate) async fn config_save(
        &self,
        runner: &GitRunner,
        scope: Scope<'_>,
        entries: &[(&str, Option<&str>)],
    ) -> Result<(), CoralError> {
        let mut changes = self.config_changes(runner, scope, entries).await?;
        // Values first and removals last, so each lands where it was checked: git drops a
        // section an unset empties, and a key set after that went to a new one at the end of the
        // file, past an include it had been read ahead of.
        changes.sort_by_key(|(_, value)| value.is_none());
        for (key, value) in changes {
            self.config_put(runner, scope, key, value).await?;
        }
        Ok(())
    }

    /// The entries [`Self::config_save`] would write, once none of them would be refused.
    pub(crate) async fn config_changes<'a>(
        &self,
        runner: &GitRunner,
        scope: Scope<'_>,
        entries: &[(&'a str, Option<&'a str>)],
    ) -> Result<Vec<(&'a str, Option<&'a str>)>, CoralError> {
        let mut changing = Vec::new();
        for &(key, value) in entries {
            if self.config_get(runner, scope, key).await?.as_deref() != value {
                changing.push((key, value));
            }
        }
        let keys: Vec<(&str, bool)> = changing
            .iter()
            .map(|(key, value)| (*key, value.is_none()))
            .collect();
        self.config_writable(runner, scope, &keys).await?;
        Ok(changing)
    }

    /// Refuses, before anything is written, when a change to one of `keys`, each with whether
    /// it is cleared, would not do what it says. A write goes to the level's own file:
    ///
    /// - a key read at `scope` from a file that level includes stays as it was, or half a save
    ///   took, and git signed with an old key under a new format;
    /// - a key cleared where an include ahead of the level's own value sets it brings that
    ///   value back, for every repository the include is for;
    /// - a key new to the level lands after the last of its section, and an include ahead of
    ///   that which sets it, conditional or not, loses it everywhere it applies.
    ///
    /// Changed in the file it comes from, or by hand, it stays the user's own.
    pub(crate) async fn config_writable(
        &self,
        runner: &GitRunner,
        scope: Scope<'_>,
        keys: &[(&str, bool)],
    ) -> Result<(), CoralError> {
        let dir = self.display_path();
        for &(key, clears) in keys {
            if matches!(scope, Scope::Repository) && worktree_s_own(runner, dir, key).await? {
                return Err(refused(format!(
                    "{key} is set in this working tree's own config.worktree, which git reads \
                     over this repository's; change it there"
                )));
            }
            // A list's own entries go and an included file's stay, still asked: the last entry
            // git read being the include's says nothing about the ones cleared.
            if !(clears && asked_in_turn(key))
                && let Some(read) = origin_in(runner, dir, scope, key, true).await?
                && origin_in(runner, dir, scope, key, false).await?.as_deref()
                    != Some(read.as_str())
            {
                return Err(refused(format!(
                    "{key} comes from {read}, which {} includes; change it there",
                    scope.named()
                )));
            }
            let what = if clears {
                "cleared here, that file's would be the one git uses"
            } else {
                "written here, this would take its place wherever that file applies"
            };
            if let Some(include) = shadowed(runner, dir, scope, key, clears).await? {
                return Err(refused(format!(
                    "{key} is also set in {include}, which {} includes ahead of it; {what}. \
                     Change it by hand",
                    scope.named()
                )));
            }
            if let Some(file) = set_ahead_of_own(runner, dir, scope, key, clears).await? {
                return Err(refused(format!(
                    "{key} is also set in {}, which git reads ahead of {}; {what}. Change it \
                     by hand",
                    file.display(),
                    scope.named()
                )));
            }
        }
        Ok(())
    }

    /// Puts `value` in place of the entry `was` of a key git reads as a list, such as
    /// `credential.helper`, leaving the rest of the list; `None` unsets that entry alone. An
    /// empty `was` is the list's reset rather than an entry, and `value` goes after it. With no
    /// `was`, `value` goes at the end of the list, and `None` empties it.
    pub(crate) async fn config_swap(
        &self,
        runner: &GitRunner,
        scope: Scope<'_>,
        key: &str,
        was: Option<&str>,
        value: Option<&str>,
    ) -> Result<(), CoralError> {
        let base = self.writer(scope);
        let Some(was) = was else {
            return match value {
                Some(value) => runner
                    .output(base.args(["--add", key, value]))
                    .await
                    .map(|_| ()),
                None => self.config_put(runner, scope, key, None).await,
            };
        };
        // `--fixed-value` takes `was` as written, where git otherwise reads it as a pattern.
        let cmd = match value {
            // Replaced, the reset went, and what it turned away was asked again ahead of the
            // new value. See gitcredentials(7), "Custom helpers".
            Some(value) if was.is_empty() => base.args(["--add", key, value]),
            Some(value) => base.args(["--fixed-value", "--replace-all", key, value, was]),
            None => base.args(["--fixed-value", "--unset-all", key, was]),
        };
        match runner.output(cmd).await {
            // 5 is "nothing was set", which for an unset is the state that was asked for.
            Ok(_) | Err(CoralError::GitExit { code: 5, .. }) => Ok(()),
            Err(e) => Err(e),
        }
    }

    fn writer(&self, scope: Scope<'_>) -> GitCommand {
        let mut base = GitCommand::write("config", self.display_path())
            .arg("config")
            .args(scope.flags());
        for (name, value) in scope.env().into_iter().flatten() {
            base = base.env(name, value);
        }
        base
    }
}
