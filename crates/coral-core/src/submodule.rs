use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use bstr::ByteSlice;

use crate::config::Scope;
use crate::error::CoralError;
use crate::process::{GitCommand, GitRunner};
use crate::repo::RepoLocation;

/// A submodule declared in `.gitmodules`.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "types.ts"))]
#[serde(rename_all = "camelCase")]
pub struct Submodule {
    /// The `.gitmodules` subsection name, which need not match the path.
    pub name: String,
    /// Slash-separated and relative to the worktree root, as git records it.
    pub path: String,
    pub url: String,
    /// The commit the superproject pins, absent when the path is not a gitlink in the index.
    pub pinned: Option<String>,
    /// True once the submodule has been cloned; only then can it be opened.
    pub initialised: bool,
}

impl RepoLocation {
    /// Lists the repository's submodules.
    ///
    /// Built from `.gitmodules` and the index rather than `git submodule status`, whose output
    /// puts an optional ` (describe)` suffix after an unquoted path and so cannot be parsed
    /// unambiguously for a path containing a space. Both reads here are NUL-delimited.
    ///
    /// # Errors
    /// Propagates a git failure other than the absent-or-empty `.gitmodules` that a repository
    /// without submodules — the overwhelming majority — presents.
    pub async fn submodules(&self, runner: &GitRunner) -> Result<Vec<Submodule>, CoralError> {
        let Some(workdir) = self.workdir.clone() else {
            // A bare repository has nowhere to check a submodule out to.
            return Ok(Vec::new());
        };

        let cmd = GitCommand::read("submodule-config", workdir.clone()).args([
            "config",
            "-f",
            ".gitmodules",
            "-z",
            "--get-regexp",
            r"^submodule\..*\.(path|url)$",
        ]);
        let out = match runner.output(cmd).await {
            Ok(out) => out,
            // `git config` exits 1 when nothing matches and 128 when the file is missing.
            Err(CoralError::GitExit { code: 1 | 128, .. }) => return Ok(Vec::new()),
            Err(e) => return Err(e),
        };

        let mut subs = parse_gitmodules(&out.stdout);
        if subs.is_empty() {
            return Ok(Vec::new());
        }

        let pinned = self.pinned_commits(runner, &workdir, &subs).await?;
        for s in &mut subs {
            s.pinned = pinned.get(&s.path).cloned();
            s.initialised = workdir.join(&s.path).join(".git").exists();
        }
        Ok(subs)
    }

    /// The commit each submodule path is pinned to in the index.
    ///
    /// Scoped to the submodule paths: an unrestricted `ls-files` walks the whole index, which
    /// on a worktree the size of the kernel's is 96k entries for at most a handful of answers.
    async fn pinned_commits(
        &self,
        runner: &GitRunner,
        workdir: &Path,
        subs: &[Submodule],
    ) -> Result<BTreeMap<String, String>, CoralError> {
        let mut cmd = GitCommand::read("submodule-pins", workdir.to_path_buf())
            .args(["ls-files", "-z", "--stage", "--"]);
        for s in subs {
            cmd = cmd.arg(&s.path);
        }
        let out = runner.output(cmd).await?;
        Ok(parse_gitlinks(&out.stdout))
    }
}

/// Parses `git config -z --get-regexp` output, whose records are `key\nvalue\0`.
///
/// A subsection name may itself contain dots, so the name is what remains after the known
/// `submodule.` prefix and `.path` or `.url` suffix are removed, not the second dot-field.
#[must_use]
pub fn parse_gitmodules(bytes: &[u8]) -> Vec<Submodule> {
    let mut found: BTreeMap<String, (Option<String>, Option<String>)> = BTreeMap::new();

    for record in bytes.split_str("\0") {
        if record.is_empty() {
            continue;
        }
        let Some((key, value)) = record.split_once_str("\n") else {
            continue;
        };
        let (Ok(key), Ok(value)) = (key.to_str(), value.to_str()) else {
            continue;
        };
        let Some(rest) = key.strip_prefix("submodule.") else {
            continue;
        };
        let entry = if let Some(name) = rest.strip_suffix(".path") {
            found.entry(name.to_owned()).or_default().0 = Some(value.to_owned());
            continue;
        } else if let Some(name) = rest.strip_suffix(".url") {
            name
        } else {
            continue;
        };
        found.entry(entry.to_owned()).or_default().1 = Some(value.to_owned());
    }

    found
        .into_iter()
        .filter_map(|(name, (path, url))| {
            // Without a path there is nothing to show or open; the url may legitimately be
            // absent for a submodule the superproject expects to be provided some other way.
            Some(Submodule {
                name,
                path: path?,
                url: url.unwrap_or_default(),
                pinned: None,
                initialised: false,
            })
        })
        .collect()
}

/// Picks the gitlinks out of `git ls-files -z --stage`, whose records are `mode sha stage\tpath`.
#[must_use]
pub fn parse_gitlinks(bytes: &[u8]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for record in bytes.split_str("\0") {
        let Some(rest) = record.strip_prefix(b"160000 ") else {
            continue;
        };
        let Some((sha, tail)) = rest.split_once_str(" ") else {
            continue;
        };
        let Some((_stage, path)) = tail.split_once_str("\t") else {
            continue;
        };
        let (Ok(sha), Ok(path)) = (sha.to_str(), path.to_str()) else {
            continue;
        };
        out.insert(path.to_owned(), sha.to_owned());
    }
    out
}

/// Which submodules the local config switches on, as `is_submodule_active` reads it.
#[derive(Default)]
struct Switches {
    with_url: HashSet<String>,
    /// Set to `active = false` by name.
    off: HashSet<String>,
    /// Whether `submodule.active` itself is set, which `git submodule init` follows.
    pathspec: bool,
}

/// A submodule's recorded commit, read from inside the submodule itself.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "types.ts"))]
#[serde(rename_all = "camelCase")]
pub struct SubmoduleRevision {
    pub oid: String,
    pub summary: String,
    /// Seconds since the epoch, as git reports author time.
    pub time: i64,
    /// True when the working copy sits exactly where the superproject pins it.
    pub in_sync: bool,
}

/// Which ssh key reaches a submodule's host: the one it is pinned to, and the one it inherits.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "types.ts"))]
#[serde(rename_all = "camelCase")]
pub struct SubmoduleSsh {
    /// The key this submodule is pinned to on its own. `None` takes the superproject's.
    pub key: Option<String>,
    /// What it is reached with when it has no key of its own.
    pub inherited: SuperprojectSsh,
}

/// What a repository sets for itself, which its submodules are handed.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "types.ts"))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SuperprojectSsh {
    Key {
        path: String,
    },
    /// Any other command, handed on whole: the agent chosen for this repository alone, or a
    /// command of the user's own.
    Command {
        command: String,
    },
    /// Nothing, so the app level, which a submodule's git reads for itself.
    #[default]
    AppLevel,
}

impl SuperprojectSsh {
    /// What to hand a submodule's git, or `None` to leave it to the app level.
    fn command(&self) -> Option<String> {
        match self {
            Self::Key { path } => Some(crate::ssh::command_for(path)),
            Self::Command { command } => Some(command.clone()),
            Self::AppLevel => None,
        }
    }
}

/// Where a submodule's own key is recorded, in the superproject's configuration.
///
/// The superproject rather than the submodule, because the clone that needs the key is the one
/// that does not exist yet. Keyed by name rather than path for the same reason git keys
/// `submodule.<name>.url` that way: the name is what a moved submodule keeps.
fn key_setting(name: &str) -> String {
    format!("coral.submodule.{name}.sshKey")
}

/// How the ssh command is handed to the git that clones the submodule, or nothing to hand.
///
/// The environment, because a submodule's git reads neither the superproject's configuration
/// nor a `-c`, which git carries in `GIT_CONFIG_PARAMETERS` and clears on the way in. Nothing
/// at all when there is nothing to hand: an empty `GIT_SSH_COMMAND` would shadow what the user
/// set by hand, exactly as an empty `core.sshCommand` does.
fn ssh_env(command: Option<&str>) -> Option<(&'static str, String)> {
    command.map(|c| ("GIT_SSH_COMMAND", c.to_owned()))
}

impl RepoLocation {
    /// The commit a submodule is pinned at, described.
    ///
    /// Read from inside the submodule, because that is the only place the commit's message
    /// lives — the superproject records an object id and nothing else.
    ///
    /// # Errors
    /// Propagates git failures. Returns `Ok(None)` for a submodule with no working copy, which
    /// has no object store to read the message out of.
    pub async fn submodule_revision(
        &self,
        runner: &GitRunner,
        path: &str,
    ) -> Result<Option<SubmoduleRevision>, CoralError> {
        let Some(workdir) = self.workdir.as_ref() else {
            return Ok(None);
        };
        let at = workdir.join(path);
        if !at.join(".git").exists() {
            return Ok(None);
        }

        let out = runner
            .output(GitCommand::read("submodule-log", &at).args([
                "log",
                "-1",
                "--format=%H%x00%s%x00%at",
                "HEAD",
            ]))
            .await?;
        let text = out.stdout.to_str_lossy();
        let mut fields = text.trim().split('\0');
        let oid = fields.next().unwrap_or_default().to_owned();
        if oid.is_empty() {
            return Ok(None);
        }
        let summary = fields.next().unwrap_or_default().to_owned();
        let time = fields
            .next()
            .unwrap_or_default()
            .trim()
            .parse()
            .unwrap_or(0);

        let pinned = self
            .submodules(runner)
            .await?
            .into_iter()
            .find(|s| s.path == path)
            .and_then(|s| s.pinned);
        Ok(Some(SubmoduleRevision {
            in_sync: pinned.as_deref() == Some(oid.as_str()),
            oid,
            summary,
            time,
        }))
    }

    /// Which key a submodule is cloned and fetched with, and which one it falls back to.
    ///
    /// # Errors
    /// Propagates git failures, and refuses a path that declares no submodule.
    pub async fn submodule_ssh(
        &self,
        runner: &GitRunner,
        path: &str,
    ) -> Result<SubmoduleSsh, CoralError> {
        let name = self.submodule_name(runner, path).await?;
        Ok(SubmoduleSsh {
            key: self.pinned_key(runner, &name).await?,
            inherited: self.superproject_ssh(runner).await?,
        })
    }

    /// Pins one submodule to a key of its own, or clears that so it takes the repository's.
    ///
    /// # Errors
    /// Propagates git failures, and refuses a path that declares no submodule.
    pub async fn set_submodule_ssh(
        &self,
        runner: &GitRunner,
        path: &str,
        key: Option<&str>,
    ) -> Result<(), CoralError> {
        let name = self.submodule_name(runner, path).await?;
        let key = key.map(str::trim).filter(|k| !k.is_empty());
        self.config_put(runner, Scope::Repository, &key_setting(&name), key)
            .await?;

        // A submodule that is already cloned has its own config, and a fetch from inside it
        // reads that and nothing else. Waiting for the next update to carry the choice across
        // would leave it authenticating as the account the user has just moved off.
        let inherited = self.superproject_ssh(runner).await?;
        let reaches = self.reaches(runner, &name, &inherited).await?;
        self.record_key(runner, path, reaches.as_deref()).await;
        Ok(())
    }

    async fn submodule_name(&self, runner: &GitRunner, path: &str) -> Result<String, CoralError> {
        self.submodules(runner)
            .await?
            .into_iter()
            .find(|s| s.path == path)
            .map(|s| s.name)
            .ok_or_else(|| CoralError::Refused {
                label: "submodule",
                detail: format!("{path} is not a submodule of this repository"),
            })
    }

    async fn pinned_key(
        &self,
        runner: &GitRunner,
        name: &str,
    ) -> Result<Option<String>, CoralError> {
        Ok(self
            .config_get(runner, Scope::Repository, &key_setting(name))
            .await?
            .filter(|k| !k.is_empty()))
    }

    /// What this repository itself sets, which is what a submodule inherits.
    ///
    /// This repository's own alone. A key set at the app level needs no help: the submodule's
    /// own git reads the same global configuration. It is this repository's that is lost,
    /// because a submodule is a different repository and reads none of it. That includes a
    /// command naming no key, which is how this repository chooses the agent over a key every
    /// other one is pinned to: handed nothing, the submodule's git would read that pin. And the
    /// working tree's `config.worktree` where git reads it: the repository's file alone handed
    /// on a key the working tree had moved off.
    async fn superproject_ssh(&self, runner: &GitRunner) -> Result<SuperprojectSsh, CoralError> {
        let Some(command) = self
            .config_get_here(runner, "core.sshCommand")
            .await?
            .filter(|c| !c.trim().is_empty())
        else {
            return Ok(SuperprojectSsh::AppLevel);
        };
        // A key only where it is Coral's own pin of one; anything more is handed on whole.
        Ok(match crate::ssh::signs_in(Some(&command)) {
            crate::ssh::SignsIn::Key { path } => SuperprojectSsh::Key { path },
            _ => SuperprojectSsh::Command { command },
        })
    }

    /// The ssh command one submodule will actually be reached with; `None` for the app level.
    async fn reaches(
        &self,
        runner: &GitRunner,
        name: &str,
        inherited: &SuperprojectSsh,
    ) -> Result<Option<String>, CoralError> {
        Ok(match self.pinned_key(runner, name).await? {
            Some(key) => Some(crate::ssh::command_for(&key)),
            None => inherited.command(),
        })
    }

    /// Changes where a submodule is cloned from.
    ///
    /// `set-url` writes `.gitmodules`, which is version-controlled, and `sync` copies it into
    /// the working configuration. Without the second step the new URL is committed but the
    /// next fetch still goes to the old one.
    ///
    /// # Errors
    /// Propagates git failures, including an unknown submodule path.
    pub async fn submodule_set_url(
        &self,
        runner: &GitRunner,
        path: &str,
        url: &str,
    ) -> Result<(), CoralError> {
        let edited_by_hand = self.gitmodules_unstaged(runner).await?;
        runner
            .output(
                GitCommand::write("submodule", self.display_path())
                    .args(["submodule", "set-url", "--"])
                    .arg(path)
                    .arg(url),
            )
            .await?;
        runner
            .output(
                GitCommand::write("submodule", self.display_path())
                    .args(["submodule", "sync"])
                    .literal_paths([path]),
            )
            .await?;
        // `set-url` writes the file and stages nothing, unlike `submodule add` and `rm`; left
        // so, the next `rm` refuses. Staging is skipped only when that would sweep up a change
        // made by hand, the same line git's own add and rm draw.
        if !edited_by_hand {
            runner
                .output(GitCommand::write("add", self.display_path()).args([
                    "add",
                    "--",
                    ".gitmodules",
                ]))
                .await?;
        }
        Ok(())
    }

    async fn gitmodules_unstaged(&self, runner: &GitRunner) -> Result<bool, CoralError> {
        let diff = GitCommand::read("diff", self.display_path()).args([
            "diff",
            "--quiet",
            "--",
            ".gitmodules",
        ]);
        Ok(runner.output_allowing(diff, &[1]).await?.code == 1)
    }

    /// Removes a submodule: its working copy, its configuration, and its clone.
    ///
    /// Three steps, and all three are needed. `deinit` empties the working copy and drops the
    /// entry from `.git/config`; `rm` removes the gitlink and the `.gitmodules` stanza; the
    /// clone under `.git/modules` is left by both, and leaving it behind is what makes adding a
    /// submodule back at the same path fail with "already exists in the index".
    ///
    /// `rm` is asked first with `--dry-run`, because `deinit` has already emptied the working
    /// copy by the time the real `rm` runs: when `rm` refused then, over a `.gitmodules` with
    /// unstaged changes, the submodule was left half deleted.
    ///
    /// # Errors
    /// Propagates git failures, including uncommitted changes inside the submodule without
    /// `force` and unstaged changes to `.gitmodules`.
    pub async fn submodule_remove(
        &self,
        runner: &GitRunner,
        path: &str,
        force: bool,
    ) -> Result<(), CoralError> {
        let name = self.clone_name(runner, path).await?;
        let mut ask = GitCommand::write("rm", self.display_path()).args(["rm", "--dry-run"]);
        if force {
            ask = ask.arg("--force");
        }
        // Literal throughout: git reads a path as a pattern too, so `lib[1]` also meant the
        // file `lib1` beside it, and removing the submodule deleted that.
        runner.output(ask.literal_paths([path])).await?;

        let mut deinit =
            GitCommand::write("submodule", self.display_path()).args(["submodule", "deinit"]);
        if force {
            deinit = deinit.arg("--force");
        }
        runner.output(deinit.literal_paths([path])).await?;

        let mut remove = GitCommand::write("rm", self.display_path()).arg("rm");
        if force {
            remove = remove.arg("--force");
        }
        runner.output(remove.literal_paths([path])).await?;
        self.undeclare(runner, path).await?;

        let Some(name) = name else {
            return Ok(());
        };
        // The clone itself, which neither of the above touches. Its key stays: it is in the
        // configuration every working tree shares, and another branch or working tree can still
        // have the submodule. Adding one by the name sets it again.
        let modules = self.git_path("modules");
        if let Some(module) = module_dir(&modules, &name).filter(|m| m.exists()) {
            std::fs::remove_dir_all(&module)?;
        }
        Ok(())
    }

    // git keeps a submodule's clone, and Coral its key, under the submodule's name, which a
    // `git mv` or a `--name` given on adding makes other than its path: by the path, another
    // submodule's clone went, its unpushed commits with it. Undeclared, it has no name but the
    // clone its folder's `.git` points into, and none that another submodule goes by. Read
    // before `rm` drops the stanza and the folder.
    async fn clone_name(
        &self,
        runner: &GitRunner,
        path: &str,
    ) -> Result<Option<String>, CoralError> {
        let declared = self.submodules(runner).await?;
        if let Some(own) = declared.iter().find(|s| s.path == path) {
            return Ok(Some(own.name.clone()));
        }
        let Some(name) = self
            .clone_pointed_to(path)
            .filter(|name| !declared.iter().any(|s| &s.name == name))
        else {
            return Ok(None);
        };
        Ok(self.works_in(runner, path).await?.then_some(name))
    }

    // Whether another working tree's `.gitmodules` declares a submodule by the name. A broken or
    // missing file declares none: the add it decides for has already happened.
    async fn named_elsewhere(&self, runner: &GitRunner, name: &str) -> Result<bool, CoralError> {
        let here = self.display_path();
        for tree in self.worktrees(runner).await? {
            let tree = Path::new(&tree.path);
            if same_folder(tree, here) {
                continue;
            }
            let read = GitCommand::read("submodule-config", here)
                .args(["config", "-f"])
                .arg(tree.join(".gitmodules"))
                .args(["--get", &format!("submodule.{name}.path")]);
            if runner.output_allowing(read, &[1, 128]).await?.code == 0 {
                return Ok(true);
            }
        }
        Ok(false)
    }

    // A copy of a submodule's folder points into the same clone, whose `core.worktree` still
    // names the first: git reads that one as the top of the copy, and only the first is the
    // clone's own.
    async fn works_in(&self, runner: &GitRunner, path: &str) -> Result<bool, CoralError> {
        let folder = self.display_path().join(path);
        let top = GitCommand::read("submodule-top", folder.clone()).args([
            "rev-parse",
            "--path-format=absolute",
            "--show-toplevel",
        ]);
        let out = runner.output_allowing(top, &[128]).await?;
        let shown = String::from_utf8_lossy(&out.stdout);
        let shown = Path::new(shown.trim_end_matches(['\n', '\r']));
        Ok(out.code == 0 && same_folder(shown, &folder))
    }

    // The name of the clone under `.git/modules` that the folder's `.git` file points into, or
    // `None` where it is no such file or points elsewhere.
    fn clone_pointed_to(&self, path: &str) -> Option<String> {
        let folder = self.display_path().join(path);
        let text = std::fs::read_to_string(folder.join(".git")).ok()?;
        let clone = folder
            .join(text.strip_prefix("gitdir:")?.trim())
            .canonicalize()
            .ok()?;
        let modules = self.git_path("modules").canonicalize().ok()?;
        let names = clone
            .strip_prefix(&modules)
            .ok()?
            .components()
            .map(|part| part.as_os_str().to_str())
            .collect::<Option<Vec<_>>>()?;
        (!names.is_empty()).then(|| names.join("/"))
    }

    // `rm` drops the stanza through a section matcher that stops at the first `]`, inside the
    // quotes too, so it left `[submodule "lib[1]"]` behind and the deleted submodule was listed
    // as one not yet cloned. Unsetting the keys goes through git's full parser, and a section
    // with no keys declares nothing. `rm` has already refused over unstaged changes to the
    // file, so staging it takes this edit alone.
    async fn undeclare(&self, runner: &GitRunner, path: &str) -> Result<(), CoralError> {
        let list = GitCommand::read("submodule-config", self.display_path()).args([
            "config",
            "-f",
            ".gitmodules",
            "-z",
            "--list",
        ]);
        let out = match runner.output(list).await {
            Ok(out) => out,
            Err(CoralError::GitExit { code: 1 | 128, .. }) => return Ok(()),
            Err(e) => return Err(e),
        };
        let Some(declared) = parse_gitmodules(&out.stdout)
            .into_iter()
            .find(|s| s.path == path)
        else {
            return Ok(());
        };
        let prefix = format!("submodule.{}.", declared.name);
        let keys: HashSet<&str> = out
            .stdout
            .split_str("\0")
            .filter_map(|record| record.split_str("\n").next()?.to_str().ok())
            .filter(|key| {
                key.strip_prefix(&prefix)
                    .is_some_and(|variable| !variable.is_empty() && !variable.contains('.'))
            })
            .collect();
        for key in keys {
            let unset = GitCommand::write("submodule-config", self.display_path()).args([
                "config",
                "-f",
                ".gitmodules",
                "--unset-all",
                key,
            ]);
            runner.output(unset).await?;
        }
        let stage =
            GitCommand::write("add", self.display_path()).args(["add", "--", ".gitmodules"]);
        runner.output(stage).await?;
        Ok(())
    }

    /// Adds a submodule: cloned, declared in `.gitmodules`, staged, and with any submodules of
    /// its own cloned as well.
    ///
    /// git derives the path from the URL when none is given, so the one added is found as the
    /// entry that is new afterwards rather than by repeating git's rule here.
    ///
    /// The key goes in the environment, for the reason given on [`Self::submodule_init`]: the
    /// clone runs in the new submodule's own configuration. `git submodule add` stops at the top
    /// level, so the update that follows clones the nested ones and records the key in the new
    /// clone. It checks out the commit that was just cloned, so a `branch` stays checked out.
    ///
    /// # Errors
    /// Refuses a bare repository. Propagates git failures: a URL that cannot be reached, a path
    /// already in the index, and a local path while `protocol.file.allow` keeps the file
    /// transport from submodules, which Coral leaves as git sets it (CVE-2022-39253).
    pub async fn submodule_add(
        &self,
        runner: &GitRunner,
        url: &str,
        path: Option<&str>,
        branch: Option<&str>,
        key: Option<&str>,
    ) -> Result<Submodule, CoralError> {
        if self.workdir.is_none() {
            return Err(CoralError::Refused {
                label: "add a submodule",
                detail: "a bare repository has no working tree to check one out into".to_owned(),
            });
        }
        let before = self.submodules(runner).await?;
        let key = key.map(str::trim).filter(|k| !k.is_empty());
        let reaches = match key {
            Some(k) => Some(crate::ssh::command_for(k)),
            None => self.superproject_ssh(runner).await?.command(),
        };
        let branch = branch.map(str::trim).filter(|b| !b.is_empty());
        // git keeps the spaces a path ends in: trimmed, a repository already at `lib` was taken
        // in for `lib `, at a commit the URL does not have.
        let path = path.filter(|p| !p.is_empty());
        let cmd = add_command(
            self.display_path(),
            url.trim(),
            path,
            branch,
            reaches.as_deref(),
        );
        runner.output(cmd).await?;

        // New to .gitmodules, or named there already with nothing recorded: git adds over a
        // declaration whose gitlink was removed by hand and its entry left behind.
        let added = self
            .submodules(runner)
            .await?
            .into_iter()
            .find(|s| {
                before
                    .iter()
                    .find(|b| b.path == s.path)
                    .is_none_or(|b| b.pinned.is_none() && s.pinned.is_some())
            })
            .ok_or_else(|| CoralError::Protocol {
                label: "submodule add",
                detail: "git succeeded but declared no new submodule".to_owned(),
            })?;
        // None chosen clears a key left by a submodule removed under the name, which was
        // another repository's: unless another working tree has one by the name still, whose
        // key it is.
        if key.is_some() || !self.named_elsewhere(runner, &added.name).await? {
            self.config_put(runner, Scope::Repository, &key_setting(&added.name), key)
                .await?;
        }
        self.submodule_init(runner, std::slice::from_ref(&added.path), true, false)
            .await?;
        Ok(added)
    }

    /// Clones and checks out a submodule's working copy.
    ///
    /// `git submodule update --init` rather than a bare `clone`: the URL, the branch and the
    /// commit to check out all come from the parent's configuration and its gitlink, and
    /// cloning by hand would have to reproduce every one of them.
    ///
    /// No paths at all updates every submodule, which is what the reference offers on the
    /// section itself; naming some leaves the rest where they are, so cloning the ones with no
    /// working copy does not also move one the user moved on purpose. `remote` moves each to the
    /// tip of its configured branch rather than to the commit the superproject records.
    ///
    /// **The key goes in the environment.** git runs each submodule's clone and fetch as a
    /// child process in that submodule's own configuration, so the `core.sshCommand` this
    /// repository was cloned with is not read at all, and `-c` is no better: git puts a `-c`
    /// into `GIT_CONFIG_PARAMETERS`, which it clears before entering a submodule. Measured
    /// against a command that records every time it is run: named in the superproject's local
    /// config it was used not once, and the same command in the environment was used for every
    /// attempt. Without this a private submodule is reached as whoever the agent offers first,
    /// and the host answers that the repository does not exist — the failure
    /// `docs/DECISIONS.md` describes, arriving where nothing mentions a key.
    ///
    /// **One `git submodule update` per submodule**, rather than one naming them all. git clones
    /// every submodule it is given before it checks any out, and a single failed clone aborts
    /// the lot: a submodule that only needed checking out was left registered with nothing in
    /// it and every file staged as deleted, and no later update put the files back, because its
    /// HEAD was already the commit recorded. One each also lets each carry its own key.
    ///
    /// # Errors
    /// Propagates git failures, including a URL that cannot be reached: the first, once every
    /// other submodule named has been tried, and [`CoralError::Refused`] naming which were
    /// updated when some were.
    pub async fn submodule_init(
        &self,
        runner: &GitRunner,
        paths: &[String],
        recursive: bool,
        remote: bool,
    ) -> Result<(), CoralError> {
        let inherited = self.superproject_ssh(runner).await?;
        let mut updated = Vec::new();
        let mut failed = Vec::new();
        for (only, ssh) in self.update_runs(runner, paths, &inherited).await? {
            let cmd = self.update_command(&only, recursive, remote, ssh.as_deref());
            match runner.output(cmd).await {
                Ok(_) => updated.push(only),
                Err(e) => failed.push((only, e)),
            }
        }
        self.record_keys(runner, &inherited).await;
        partly(&updated, failed)
    }

    /// Each submodule to update, with the ssh command that reaches it; every one when `paths`
    /// is empty.
    async fn update_runs(
        &self,
        runner: &GitRunner,
        paths: &[String],
        inherited: &SuperprojectSsh,
    ) -> Result<Vec<(String, Option<String>)>, CoralError> {
        let declared = self.submodules(runner).await?;
        if let Some(unknown) = paths
            .iter()
            .find(|p| !declared.iter().any(|s| &s.path == *p))
        {
            return Err(CoralError::Refused {
                label: "submodule",
                detail: format!("{unknown} is not a submodule of this repository"),
            });
        }
        let every = if paths.is_empty() {
            Some(self.active_submodules(runner, &declared).await?)
        } else {
            None
        };
        let mut runs = Vec::new();
        for s in declared {
            let wanted = match &every {
                Some(active) => s.pinned.is_some() && active.contains(&s.name),
                None => paths.contains(&s.path),
            };
            if wanted {
                let ssh = self.reaches(runner, &s.name, inherited).await?;
                runs.push((s.path, ssh));
            }
        }
        Ok(runs)
    }

    /// The names of the submodules git would update with no path given.
    ///
    /// Naming a path to `git submodule update --init` initialises it whatever
    /// `submodule.active` says, so "every submodule" asks `git submodule init` first, which
    /// does follow it, and then takes the ones it left with a URL and not switched off. The
    /// rule is git's `is_submodule_active`.
    ///
    /// Without a `submodule.active` pathspec, a bare `git submodule init` initialises every
    /// declared submodule and switches one set to `active = false` back on, so it is named the
    /// others instead.
    async fn active_submodules(
        &self,
        runner: &GitRunner,
        declared: &[Submodule],
    ) -> Result<HashSet<String>, CoralError> {
        let before = self.switches(runner).await?;
        let init = GitCommand::write("submodule", self.display_path()).args(["submodule", "init"]);
        let init = if before.off.is_empty() || before.pathspec {
            Some(init)
        } else {
            let on: Vec<&str> = declared
                .iter()
                .filter(|s| !before.off.contains(&s.name))
                .map(|s| s.path.as_str())
                .collect();
            (!on.is_empty()).then(|| init.literal_paths(on))
        };
        if let Some(init) = init {
            runner.output(init).await?;
        }
        let after = self.switches(runner).await?;
        Ok(&after.with_url - &after.off)
    }

    /// What the local config says about which submodules are on.
    async fn switches(&self, runner: &GitRunner) -> Result<Switches, CoralError> {
        let cmd = GitCommand::read("config", self.display_path()).args([
            "config",
            "--local",
            "-z",
            "--get-regexp",
            r"^submodule\.(active|.*\.(url|active))$",
        ]);
        let out = match runner.output(cmd).await {
            Ok(out) => out.stdout,
            Err(CoralError::GitExit { code: 1, .. }) => Vec::new(),
            Err(e) => return Err(e),
        };
        let mut switches = Switches::default();
        for record in out.split(|b| *b == 0).filter(|r| !r.is_empty()) {
            let record = String::from_utf8_lossy(record);
            let (key, value) = record.split_once('\n').unwrap_or((&record, ""));
            let Some(rest) = key.strip_prefix("submodule.") else {
                continue;
            };
            if rest == "active" {
                switches.pathspec = true;
            } else if let Some(name) = rest.strip_suffix(".url") {
                switches.with_url.insert(name.to_owned());
            } else if let Some(name) = rest.strip_suffix(".active")
                && value.trim() == "false"
            {
                switches.off.insert(name.to_owned());
            }
        }
        Ok(switches)
    }

    fn update_command(
        &self,
        only: &str,
        recursive: bool,
        remote: bool,
        ssh: Option<&str>,
    ) -> GitCommand {
        let mut cmd = GitCommand::network("submodule", self.display_path()).args([
            "submodule",
            "update",
            "--init",
            "--progress",
        ]);
        if recursive {
            cmd = cmd.arg("--recursive");
        }
        // Without this the submodule is checked out at the commit the superproject records,
        // which is what "update" means most of the time. With it, git fetches the configured
        // branch and moves to its tip — a different operation, and one that changes what the
        // superproject will record next.
        if remote {
            cmd = cmd.arg("--remote");
        }
        // Literal, so a submodule whose path starts with a dash is not read as a flag and one
        // named like a pattern does not update the others it matches.
        cmd = cmd.literal_paths([only]);
        if let Some((name, value)) = ssh_env(ssh) {
            cmd = cmd.env(name, value);
        }
        cmd
    }

    /// Writes what each submodule was reached with into that submodule's own clone.
    ///
    /// A fetch from inside a submodule — which is what the window does once one is open in a
    /// tab — is a git that reads only the submodule's configuration, so without this the key
    /// would reach the first clone and nothing after it.
    ///
    /// Cleared as well as written. A submodule left holding a key the superproject no longer
    /// uses authenticates as the wrong account, which is the failure the whole arrangement
    /// exists to prevent.
    ///
    /// A failure here leaves a perfectly good working copy, so it is logged and the update
    /// stands — the key can still be set from the submodule's own settings.
    async fn record_keys(&self, runner: &GitRunner, inherited: &SuperprojectSsh) {
        let Ok(subs) = self.submodules(runner).await else {
            return;
        };
        for s in subs.into_iter().filter(|s| s.initialised) {
            match self.reaches(runner, &s.name, inherited).await {
                Ok(ssh) => self.record_key(runner, &s.path, ssh.as_deref()).await,
                Err(e) => tracing::warn!(error = %e, path = s.path, "could not read its key"),
            }
        }
    }

    /// Writes one ssh command into one submodule's clone, if there is a clone yet to write it
    /// into.
    ///
    /// Only `core.sshCommand` and the note of what was handed, rather than `set_ssh_local`,
    /// which would also unset the public key and the credential helper that clone may have
    /// been given by hand.
    async fn record_key(&self, runner: &GitRunner, path: &str, command: Option<&str>) {
        let Some(workdir) = self.workdir.as_ref() else {
            return;
        };
        let at = workdir.join(path);
        if !at.join(".git").exists() {
            // Nothing cloned yet; the update that clones it writes the key on its way through.
            return;
        }
        let wrote = if through_a_link(workdir, path) {
            Err(CoralError::Refused {
                label: "hand the key down",
                detail: format!("{path} is reached through a link, which git will not use"),
            })
        } else {
            self.record_key_in(runner, path, &at, command).await
        };
        if let Err(e) = wrote {
            tracing::warn!(error = %e, path, "could not record the key in the submodule");
        }
    }

    async fn record_key_in(
        &self,
        runner: &GitRunner,
        path: &str,
        at: &Path,
        command: Option<&str>,
    ) -> Result<(), CoralError> {
        // A path `.gitmodules` names that the index holds no submodule at is not one to git:
        // the repository there is the user's own, and its command went for the superproject's.
        if !self.gitlink_at(runner, path).await? {
            return Err(CoralError::Refused {
                label: "hand the key down",
                detail: format!("{path} is not a submodule in the index"),
            });
        }
        match RepoLocation::discover(runner, at).await {
            Ok(loc) if is_clone_at(&loc, at) => loc.put_handed_command(runner, command).await,
            // A `.git` git does not take for a repository: discovery went up to this one, and
            // the submodule's key went over its own command.
            Ok(_) => Err(CoralError::Refused {
                label: "hand the key down",
                detail: format!("{path}/.git is not a repository git can open"),
            }),
            Err(e) => Err(e),
        }
    }

    async fn gitlink_at(&self, runner: &GitRunner, path: &str) -> Result<bool, CoralError> {
        let out = runner
            .output(
                GitCommand::read("submodule-pins", self.display_path())
                    .args(["ls-files", "-z", "--stage"])
                    .literal_paths([path]),
            )
            .await?;
        Ok(parse_gitlinks(&out.stdout).contains_key(path))
    }

    // Nothing handed clears only what was handed, noted beside it: a command written in the
    // submodule's own clone went on every update, though nobody had chosen anything, and so did
    // a key or the agent chosen in the submodule's own settings, which write Coral's shapes. A
    // clone handed one before the note was kept keeps it until something is handed again. What
    // was handed is in the clone's own file, and read through a file included after it, it
    // passed for the user's choice and stayed there behind the include, its note gone.
    async fn put_handed_command(
        &self,
        runner: &GitRunner,
        command: Option<&str>,
    ) -> Result<(), CoralError> {
        const HANDED: &str = "coral.handedSshCommand";
        let keep = if command.is_none() {
            let now = self
                .config_get_own(runner, Scope::Repository, "core.sshCommand")
                .await?;
            let handed = self.config_get(runner, Scope::Repository, HANDED).await?;
            handed.is_none() || now != handed
        } else {
            false
        };
        if !keep {
            self.config_put(runner, Scope::Repository, "core.sshCommand", command)
                .await?;
        }
        self.config_put(runner, Scope::Repository, HANDED, command)
            .await
    }
}

fn add_command(
    at: &Path,
    url: &str,
    path: Option<&str>,
    branch: Option<&str>,
    ssh: Option<&str>,
) -> GitCommand {
    let mut cmd = GitCommand::network("submodule", at).args(["submodule", "add"]);
    if let Some(b) = branch {
        cmd = cmd.arg("-b").arg(b);
    }
    // `--` so a URL or a path starting with a dash is not read as a flag.
    cmd = cmd.arg("--").arg(url);
    if let Some(p) = path {
        cmd = cmd.arg(p);
    }
    if let Some((name, value)) = ssh_env(ssh) {
        cmd = cmd.env(name, value);
    }
    cmd
}

/// Where a submodule's own clone lives, or `None` if the path does not name somewhere under
/// `.git/modules`.
///
/// The path is read out of `.gitmodules`, which is content of the repository and so written by
/// whoever it was cloned from. `Path::join` takes an absolute argument as the whole answer and
/// keeps a `..` as a step upwards, so without this the directory about to be deleted outright
/// could be any directory at all. git refuses such a path a step earlier, and this does not
/// depend on it having done so.
fn module_dir(modules: &Path, path: &str) -> Option<PathBuf> {
    // Names alone, and at least one: `.` named the modules directory itself, every clone in it.
    let parts = Path::new(path).components();
    let named = parts.clone().next().is_some()
        && parts
            .into_iter()
            .all(|c| matches!(c, std::path::Component::Normal(_)));
    named.then(|| modules.join(path))
}

/// What updating several submodules comes to when some of them could not be.
///
/// git's reason names the one that failed and says nothing of the rest, and the window titles
/// it with all of them: "update 2 submodules failed" read as neither having been, when one was.
///
/// A host nobody has trusted yet is handed back as it is, whatever else was updated: the
/// window asks about its key and goes again, and wrapped, the key was lost and nothing asked.
fn partly(updated: &[String], failed: Vec<(String, CoralError)>) -> Result<(), CoralError> {
    let names: Vec<String> = failed.iter().map(|(path, _)| path.clone()).collect();
    let mut errors: Vec<CoralError> = failed.into_iter().map(|(_, e)| e).collect();
    if let Some(at) = errors
        .iter()
        .position(|e| matches!(e, CoralError::UnknownHostKey { .. }))
    {
        return Err(errors.swap_remove(at));
    }
    let Some(first) = errors.into_iter().next() else {
        return Ok(());
    };
    if updated.is_empty() {
        return Err(first);
    }
    let verb = |n: usize| if n == 1 { "is" } else { "are" };
    Err(CoralError::Refused {
        label: "update every submodule",
        detail: format!(
            "{} {} updated, {} {} not: {first}",
            updated.join(", "),
            verb(updated.len()),
            names.join(", "),
            verb(names.len()),
        ),
    })
}

// git will not take a submodule whose path goes through a link (submodule--helper's "expected
// submodule path not to be a symbolic link", CVE-2024-32002): through one, the clone written
// into was another, a clone of the user's own whose command the superproject's replaced.
fn through_a_link(top: &Path, path: &str) -> bool {
    let mut at = top.to_path_buf();
    Path::new(path).components().any(|part| {
        at.push(part);
        at.symlink_metadata()
            .is_ok_and(|meta| meta.file_type().is_symlink())
    })
}

fn same_folder(a: &Path, b: &Path) -> bool {
    a.canonicalize()
        .is_ok_and(|a| b.canonicalize().ok() == Some(a))
}

fn is_clone_at(loc: &RepoLocation, at: &Path) -> bool {
    let real = |p: &Path| p.canonicalize().ok();
    loc.workdir
        .as_deref()
        .and_then(real)
        .is_some_and(|top| Some(top) == real(at))
}

#[cfg(test)]
mod tests {
    use super::{
        Path, PathBuf, SuperprojectSsh, add_command, key_setting, module_dir, partly, ssh_env,
    };

    fn unknown_host() -> crate::CoralError {
        let prompt = "The authenticity of host 'git.example.invalid (192.0.2.1)' can't be \
                      established.\nED25519 key fingerprint is \
                      SHA256:mVPwvezndPv/ARoIadVY98vAC0g+P/5633yTC4d/wXE.\nAre you sure you want \
                      to continue connecting (yes/no/[fingerprint])?";
        crate::CoralError::UnknownHostKey {
            label: "submodule",
            argv: Vec::new(),
            host_key: crate::hostkey::HostKey::asked_about(prompt).expect("a prompt ssh writes"),
            stderr: String::new(),
        }
    }

    #[test]
    fn a_partial_update_still_asks_about_a_host_nobody_has_trusted() {
        // Wrapped as a refusal, the key was dropped and the window never asked; trusting it and
        // going again is how the rest gets updated.
        let err = partly(
            &["lib".to_owned()],
            vec![("tool".to_owned(), unknown_host())],
        )
        .expect_err("tool was not updated");
        assert_eq!(err.code(), "unknown_host_key");
    }

    #[test]
    fn a_partial_update_names_what_was_and_was_not_updated() {
        let failed = crate::CoralError::Refused {
            label: "submodule",
            detail: "no such repository".to_owned(),
        };
        let err = partly(&["lib".to_owned()], vec![("tool".to_owned(), failed)])
            .expect_err("tool was not updated");
        assert!(
            err.to_string().contains("lib is updated, tool is not"),
            "{err}"
        );
    }

    fn after_git(cmd: &crate::process::GitCommand) -> Vec<String> {
        let argv = cmd.redacted_argv(Path::new("git"));
        let at = argv
            .iter()
            .position(|a| a == "submodule")
            .expect("a submodule command");
        argv[at..].to_vec()
    }

    #[test]
    fn an_add_puts_the_url_after_a_double_dash() {
        let cmd = add_command(Path::new("/r"), "-u", Some("-p"), Some("dev"), None);
        assert_eq!(
            after_git(&cmd),
            ["submodule", "add", "-b", "dev", "--", "-u", "-p"]
        );
    }

    #[test]
    fn an_add_leaves_the_branch_and_path_to_git_when_none_is_given() {
        let cmd = add_command(Path::new("/r"), "https://e.x/lib.git", None, None, None);
        assert_eq!(
            after_git(&cmd),
            ["submodule", "add", "--", "https://e.x/lib.git"]
        );
    }

    #[test]
    fn the_key_is_handed_over_in_the_environment() {
        // The variable name is the whole fix, and it is the one thing a fixture cannot check:
        // `tests/ssh/run.sh` proves against a real server that this is what a submodule's git
        // reads, and that the superproject's own `core.sshCommand` is not.
        let pinned = SuperprojectSsh::Key {
            path: "/home/dev/.ssh/id_work".to_owned(),
        };
        let (name, value) = ssh_env(pinned.command().as_deref()).expect("a pinned key");
        assert_eq!(name, "GIT_SSH_COMMAND");
        assert_eq!(value, crate::ssh::command_for("/home/dev/.ssh/id_work"));
    }

    #[test]
    fn a_repository_that_sets_nothing_hands_over_nothing() {
        // An empty value would shadow whatever the user set by hand, which is why the app level
        // case writes nothing rather than something empty.
        assert!(ssh_env(SuperprojectSsh::AppLevel.command().as_deref()).is_none());
    }

    #[test]
    fn a_submodules_own_key_is_stored_under_the_name_git_stores_it_by() {
        assert_eq!(
            key_setting("external/dev-scripts"),
            "coral.submodule.external/dev-scripts.sshKey"
        );
        // git splits a key on its first and last dot, so a dotted subsection stays whole.
        assert_eq!(key_setting("a.b.c"), "coral.submodule.a.b.c.sshKey");
    }

    #[test]
    fn a_submodule_clone_lives_under_the_modules_directory() {
        let modules = Path::new("/r/.git/modules");
        assert_eq!(
            module_dir(modules, "vendor/lib"),
            Some(PathBuf::from("/r/.git/modules/vendor/lib"))
        );
    }

    #[test]
    fn a_path_that_climbs_out_names_nowhere() {
        let modules = Path::new("/r/.git/modules");
        // `.gitmodules` is content of the repository, so both of these are things a clone can
        // arrive carrying, and both used to name a directory outside it.
        assert_eq!(module_dir(modules, "../../../etc"), None);
        assert_eq!(module_dir(modules, "/etc"), None);
        assert_eq!(module_dir(modules, "vendor/../../.."), None);
    }

    #[test]
    fn a_name_that_is_no_folder_of_its_own_names_nowhere() {
        // A submodule named `.` in `.gitmodules` named the modules directory itself, and every
        // submodule's clone went with the one deleted.
        let modules = Path::new("/r/.git/modules");
        for name in [".", "", "./", "./."] {
            assert_eq!(module_dir(modules, name), None, "{name:?}");
        }
    }
}
