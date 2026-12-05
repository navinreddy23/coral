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

// The file git reads one key's value at a level from, with or without the files it includes.
async fn origin_in(
    runner: &GitRunner,
    dir: &Path,
    scope: Scope<'_>,
    key: &str,
    includes: bool,
) -> Result<Option<String>, CoralError> {
    let cmd = reader(dir, scope, includes).args(["--show-origin", "-z", "--get", key]);
    match runner.output(cmd).await {
        Ok(out) => {
            let said = String::from_utf8_lossy(&out.stdout);
            let origin = said.split('\0').next().unwrap_or_default();
            Ok(Some(
                origin.strip_prefix("file:").unwrap_or(origin).to_owned(),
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
        let mut changing = Vec::new();
        for &(key, value) in entries {
            if self.config_get(runner, scope, key).await?.as_deref() != value {
                changing.push((key, value));
            }
        }
        let keys: Vec<&str> = changing.iter().map(|(key, _)| *key).collect();
        self.config_writable(runner, scope, &keys).await?;
        for (key, value) in changing {
            self.config_put(runner, scope, key, value).await?;
        }
        Ok(())
    }

    /// Refuses, before anything is written, when one of `keys` is read at `scope` from a file
    /// that level includes. A write goes to the level's own file, which git reads first: the
    /// change made nothing, or half a save took, and git signed with an old key under a new
    /// format. Changed in the file it comes from, it stays the user's own.
    pub(crate) async fn config_writable(
        &self,
        runner: &GitRunner,
        scope: Scope<'_>,
        keys: &[&str],
    ) -> Result<(), CoralError> {
        for &key in keys {
            let dir = self.display_path();
            let Some(read) = origin_in(runner, dir, scope, key, true).await? else {
                continue;
            };
            if origin_in(runner, dir, scope, key, false).await?.as_deref() == Some(read.as_str()) {
                continue;
            }
            return Err(CoralError::Refused {
                label: "save",
                detail: format!(
                    "{key} comes from {read}, which {} includes; change it there",
                    scope.named()
                ),
            });
        }
        Ok(())
    }

    /// Puts `value` in place of the entry `was` of a key git reads as a list, such as
    /// `credential.helper`, leaving the rest of the list; `None` unsets that entry alone.
    pub(crate) async fn config_swap(
        &self,
        runner: &GitRunner,
        scope: Scope<'_>,
        key: &str,
        was: Option<&str>,
        value: Option<&str>,
    ) -> Result<(), CoralError> {
        let Some(was) = was else {
            return self.config_put(runner, scope, key, value).await;
        };
        // `--fixed-value` takes `was` as written, where git otherwise reads it as a pattern.
        let base = self.writer(scope).arg("--fixed-value");
        let cmd = match value {
            Some(value) => base.args(["--replace-all", key, value, was]),
            None => base.args(["--unset-all", key, was]),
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
