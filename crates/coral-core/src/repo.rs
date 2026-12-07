use std::path::{Path, PathBuf};

use crate::error::CoralError;
use crate::process::{GitCommand, GitRunner, GitVersion};

/// Where HEAD points.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "types.ts"))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Head {
    Branch {
        name: String,
    },
    Detached {
        oid: String,
    },
    /// A branch that exists symbolically but has no commit yet — a fresh `git init`.
    Unborn {
        name: String,
    },
}

/// The multi-step operation the repository is in the middle of, detected from the files git
/// leaves in the git dir rather than from porcelain.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "types.ts"))]
#[serde(rename_all = "snake_case")]
pub enum OpState {
    Clean,
    Merge,
    Rebase,
    CherryPick,
    Revert,
    Bisect,
}

/// The paths that identify a repository. Cheap to clone and carried by every engine task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepoLocation {
    /// Worktree root. `None` for a bare repository.
    pub workdir: Option<PathBuf>,
    /// This worktree's git dir — `.git/worktrees/<name>` for a linked worktree.
    pub git_dir: PathBuf,
    /// The shared git dir. Differs from `git_dir` only in linked worktrees; refs and objects
    /// live here.
    pub common_dir: PathBuf,
    pub is_bare: bool,
}

/// What `coral open` reports.
#[derive(Clone, Debug, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "types.ts"))]
#[serde(rename_all = "camelCase")]
pub struct RepoInfo {
    pub path: PathBuf,
    pub git_dir: PathBuf,
    pub common_dir: PathBuf,
    pub is_bare: bool,
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub git_version: GitVersion,
    pub head: Head,
    pub state: OpState,
    /// Whether a commit-graph is present. Its absence is the single biggest predictor of a
    /// slow first paint on a large repository.
    pub commit_graph: bool,
    /// A shallow clone: some commits' parents were never fetched, so history stops short.
    pub shallow: bool,
}

/// Whether a repository is still at `at`.
///
/// Cheap and synchronous, for lists of paths recorded earlier: [`RepoLocation::discover`] runs
/// git and walks upward, which would report the parent of a directory someone deleted. A
/// worktree has `.git`, a bare repository has `HEAD` in the directory itself.
#[must_use]
pub fn present(at: &Path) -> bool {
    at.join(".git").exists() || at.join("HEAD").exists()
}

impl RepoLocation {
    /// Resolves `path` to a repository.
    ///
    /// # Errors
    /// [`CoralError::NotARepository`] if `path` is not inside a git repository.
    pub async fn discover(runner: &GitRunner, path: &Path) -> Result<Self, CoralError> {
        // Somebody pointing at a repository often points at its `.git`, and a file chooser that
        // shows hidden entries puts that one click away. git will not name a work tree from
        // inside one: `--show-toplevel` exits "this operation must be run in a work tree", and
        // that was the whole answer — a tab called `.git` reporting a failure about a directory
        // the user did not mean. The repository is the one holding it. A bare repository is
        // named for itself rather than `.git`, and a linked worktree's git dir is deeper, so
        // neither arrives here.
        let path = match path.file_name() {
            Some(name) if name == ".git" => path.parent().unwrap_or(path),
            _ => path,
        };
        let out = runner
            .output(
                GitCommand::read("rev-parse", path)
                    .args(["rev-parse", "--path-format=absolute"])
                    .args(["--git-dir", "--git-common-dir", "--is-bare-repository"]),
            )
            .await
            .map_err(|e| match e {
                // git exits 128 with "not a git repository"; anything else is a real failure.
                CoralError::GitExit { code: 128, .. } => {
                    CoralError::NotARepository(path.to_path_buf())
                }
                other => other,
            })?;

        let text = String::from_utf8_lossy(&out.stdout);
        let mut lines = text.lines();
        let git_dir = PathBuf::from(next_line(&mut lines, "git-dir")?);
        let common_dir = PathBuf::from(next_line(&mut lines, "git-common-dir")?);
        let is_bare = next_line(&mut lines, "is-bare-repository")? == "true";

        let workdir = if is_bare {
            None
        } else {
            Some(Self::toplevel(runner, path).await?)
        };
        Ok(Self {
            workdir,
            git_dir,
            common_dir,
            is_bare,
        })
    }

    async fn toplevel(runner: &GitRunner, path: &Path) -> Result<PathBuf, CoralError> {
        let out = runner
            .output(GitCommand::read("rev-parse", path).args([
                "rev-parse",
                "--path-format=absolute",
                "--show-toplevel",
            ]))
            .await?;
        let text = String::from_utf8_lossy(&out.stdout);
        Ok(PathBuf::from(text.trim_end_matches(['\n', '\r'])))
    }

    /// The directory the UI shows for this repository.
    #[must_use]
    pub fn display_path(&self) -> &Path {
        self.workdir.as_deref().unwrap_or(&self.git_dir)
    }

    /// Resolves a path inside this worktree's git dir.
    #[must_use]
    pub fn git_path(&self, name: &str) -> PathBuf {
        self.git_dir.join(name)
    }

    /// True when the shared object store carries a commit-graph.
    #[must_use]
    pub fn has_commit_graph(&self) -> bool {
        let info = self.common_dir.join("objects").join("info");
        info.join("commit-graph").exists() || info.join("commit-graphs").is_dir()
    }

    /// Reads the in-progress operation from the git dir. Faster and more reliable than
    /// porcelain, which only tells you that files are unmerged.
    /// Whether the stopped operation is `git am` rather than a rebase.
    ///
    /// Both leave `rebase-apply` behind, and git tells them apart by a marker inside it: `am`
    /// writes `applying`, a rebase on the same backend writes `rebasing`. The distinction is
    /// invisible in the window — the two stop the same way and are settled the same way — but
    /// it decides which subcommand continues them, and `git rebase --continue` during an `am`
    /// fails saying no rebase is in progress.
    #[must_use]
    pub fn applying_patches(&self) -> bool {
        self.git_path("rebase-apply/applying").exists()
    }

    #[must_use]
    pub fn op_state(&self) -> OpState {
        // rebase-merge covers interactive and merge-backend rebases; rebase-apply covers the
        // am-backend and `git am` itself.
        if self.git_path("rebase-merge").is_dir() || self.git_path("rebase-apply").is_dir() {
            OpState::Rebase
        } else if self.git_path("MERGE_HEAD").exists() {
            OpState::Merge
        } else if self.git_path("CHERRY_PICK_HEAD").exists() {
            OpState::CherryPick
        } else if self.git_path("REVERT_HEAD").exists() {
            OpState::Revert
        } else if self.git_path("BISECT_LOG").exists() {
            OpState::Bisect
        } else {
            OpState::Clean
        }
    }

    /// Reads HEAD, distinguishing an unborn branch from a detached one.
    ///
    /// # Errors
    /// Propagates unexpected git failures.
    pub async fn head(&self, runner: &GitRunner) -> Result<Head, CoralError> {
        let dir = self.display_path();
        let symbolic = runner
            .output(GitCommand::read("symbolic-ref", dir).args(["symbolic-ref", "--quiet", "HEAD"]))
            .await;

        match symbolic {
            Ok(out) => {
                // The full name, not `--short`: a branch `tags/v1` beside a tag `v1` is
                // `heads/tags/v1` in git's short form, which checks out as the commit.
                let full = String::from_utf8_lossy(&out.stdout).trim().to_owned();
                let name = full.strip_prefix("refs/heads/").unwrap_or(&full).to_owned();
                if self.resolve_rev(runner, "HEAD").await?.is_some() {
                    Ok(Head::Branch { name })
                } else {
                    Ok(Head::Unborn { name })
                }
            }
            // Exit 1 from symbolic-ref means HEAD is not symbolic, i.e. detached.
            Err(CoralError::GitExit { code: 1, .. }) => {
                let oid = self.resolve_rev(runner, "HEAD").await?.ok_or_else(|| {
                    CoralError::Protocol {
                        label: "symbolic-ref",
                        detail: "HEAD is neither symbolic nor resolvable".to_owned(),
                    }
                })?;
                Ok(Head::Detached { oid })
            }
            Err(other) => Err(other),
        }
    }

    /// Resolves a revision to a full oid, or `None` when it does not exist.
    async fn resolve_rev(
        &self,
        runner: &GitRunner,
        rev: &str,
    ) -> Result<Option<String>, CoralError> {
        let out = runner
            .output(GitCommand::read("rev-parse", self.display_path()).args([
                "rev-parse",
                "--verify",
                "--quiet",
                &format!("{rev}^{{commit}}"),
            ]))
            .await;
        match out {
            Ok(o) => Ok(Some(String::from_utf8_lossy(&o.stdout).trim().to_owned())),
            // `--quiet` turns "no such revision" into a silent exit 1.
            Err(CoralError::GitExit { code: 1, .. }) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Reads the working tree state.
    ///
    /// # Errors
    /// Propagates git failures and [`CoralError::Protocol`] if the output does not parse.
    pub async fn status(&self, runner: &GitRunner) -> Result<crate::status::Status, CoralError> {
        self.status_listing(runner, None).await
    }

    /// The working tree state with every untracked file named, one by one, whatever
    /// `status.showUntrackedFiles` says: what a guard against writing over one has to see.
    ///
    /// # Errors
    /// As [`Self::status`].
    pub async fn status_every_untracked(
        &self,
        runner: &GitRunner,
    ) -> Result<crate::status::Status, CoralError> {
        self.status_listing(runner, Some("--untracked-files=all"))
            .await
    }

    async fn status_listing(
        &self,
        runner: &GitRunner,
        untracked: Option<&str>,
    ) -> Result<crate::status::Status, CoralError> {
        let out = runner
            .output(
                GitCommand::status("status", self.display_path())
                    .args(["status", "--porcelain=v2", "-z", "--branch", "--show-stash"])
                    .args(untracked),
            )
            .await?;
        crate::status::Status::parse(&out.stdout)
    }

    /// Lists every ref, with upstream tracking for local branches.
    ///
    /// # Errors
    /// Propagates git failures and [`CoralError::Protocol`] if the output does not parse.
    pub async fn refs(&self, runner: &GitRunner) -> Result<Vec<crate::refs::GitRef>, CoralError> {
        let out = runner
            .output(
                GitCommand::read("for-each-ref", self.display_path())
                    .arg("for-each-ref")
                    .arg(format!("--format={}", crate::refs::FORMAT)),
            )
            .await?;
        crate::refs::parse(&out.stdout)
    }

    /// Diffs the worktree, or the index when `staged`, optionally limited to `paths`.
    ///
    /// Three git invocations rather than one: numstat gives unambiguous paths and counts,
    /// name-status distinguishes add from delete from rename, and the patch supplies hunks.
    /// The patch header cannot be trusted for paths — `diff --git a/x b/y` is ambiguous when a
    /// path contains a space, which git does not quote.
    ///
    /// # Errors
    /// Propagates git failures and [`CoralError::Protocol`] if the output does not parse.
    pub async fn diff(
        &self,
        runner: &GitRunner,
        staged: bool,
        paths: &[&str],
        options: crate::diff::DiffOptions,
    ) -> Result<Vec<crate::diff::FileDiff>, CoralError> {
        let against: &[&str] = if staged { &["--cached"] } else { &[] };
        self.working_diff(runner, against, paths, options).await
    }

    /// Diffs the working tree against `rev`: everything since that commit, staged or not.
    ///
    /// # Errors
    /// Propagates git failures, including an unknown revision, and [`CoralError::Protocol`] if
    /// the output does not parse.
    pub async fn diff_since(
        &self,
        runner: &GitRunner,
        rev: &str,
        paths: &[&str],
        options: crate::diff::DiffOptions,
    ) -> Result<Vec<crate::diff::FileDiff>, CoralError> {
        self.working_diff(runner, &["--end-of-options", rev], paths, options)
            .await
    }

    /// The three invocations every diff of the working tree is built from, against the index
    /// (no `against`), against `HEAD` from the index (`--cached`), or against a commit.
    async fn working_diff(
        &self,
        runner: &GitRunner,
        against: &[&str],
        paths: &[&str],
        options: crate::diff::DiffOptions,
    ) -> Result<Vec<crate::diff::FileDiff>, CoralError> {
        let base = |args: &[&str]| {
            GitCommand::status("diff", self.display_path())
                .arg("diff")
                .arg("-M")
                .args(args)
                .args(against)
                .literal_paths(paths)
        };

        let numstat = runner.output(base(&["-z", "--numstat"])).await?;
        let mut files = crate::diff::parse_numstat(&numstat.stdout)?;
        if files.is_empty() {
            return Ok(files);
        }

        let names = runner.output(base(&["-z", "--name-status"])).await?;
        crate::diff::apply_name_status(&mut files, &names.stdout)?;

        let patch = runner.output(base(&options.flags())).await?;
        crate::diff::apply_patch(&mut files, &patch.stdout, options)?;
        crate::diff::recount(&mut files, options);

        // What the repository holds for a path in Git LFS is a pointer of three lines, so its
        // diff is two changed lines of pointer. Staging one of them left the index holding a
        // pointer with no object named in it at all.
        let lfs = self
            .in_lfs(runner, files.iter().map(|f| f.path.as_slice()))
            .await?;
        for file in files
            .iter_mut()
            .filter(|f| lfs.contains(&f.path.to_string()))
        {
            file.binary = true;
            file.added = None;
            file.removed = None;
            file.hunks.clear();
        }
        Ok(files)
    }

    /// Whether an untracked file is larger than the biggest patch that is read whole.
    fn past_the_guard(&self, path: &str) -> bool {
        std::fs::metadata(self.display_path().join(path))
            .is_ok_and(|m| m.len() > crate::diff::LARGE_PATCH_BYTES as u64)
    }

    /// What to say about an untracked file too large to read: that it is new, how much of it
    /// there is, and that its contents were left alone.
    ///
    /// `--numstat` rather than the patch, because its answer is one line whatever the file
    /// holds — the counts for a text file and `-` for a binary one, which is git's own rule
    /// and the same one the tracked side uses.
    async fn oversized(
        &self,
        runner: &GitRunner,
        path: &str,
    ) -> Result<crate::diff::FileDiff, CoralError> {
        let out = runner
            .output_allowing(
                GitCommand::status("diff", self.display_path())
                    .args(["diff", "--no-index", "--numstat", "--", "/dev/null"])
                    .arg(path),
                &[1],
            )
            .await?;
        let counted = crate::diff::parse_numstat(&out.stdout)?;
        let (added, removed, binary) = counted
            .first()
            .map_or((None, None, false), |f| (f.added, f.removed, f.binary));

        Ok(crate::diff::FileDiff {
            path: path.into(),
            old_path: None,
            change: crate::diff::FileChange::Added,
            binary,
            added,
            removed,
            hunks: Vec::new(),
            mode: None,
            too_large: true,
        })
    }

    /// The whole of an untracked file, as a diff against nothing.
    ///
    /// `git diff` knows about tracked paths only, so a file git has never seen produces no
    /// diff at all — and the panel said the file had no changes, about a file that is nothing
    /// but change. `--no-index` compares two paths on disk instead of consulting the index,
    /// which is what shows the file added end to end.
    ///
    /// `Ok(None)` for a path git already tracks, or one it is ignoring: the caller cannot know
    /// which it has, and answering with the whole file for a tracked one would claim every
    /// line of it was new.
    ///
    /// # Errors
    /// Propagates git failures. Exit 1 is not one: `--no-index` uses it to say the two paths
    /// differ, which is the reason it was run.
    pub async fn untracked_diff(
        &self,
        runner: &GitRunner,
        path: &str,
        options: crate::diff::DiffOptions,
    ) -> Result<Option<crate::diff::FileDiff>, CoralError> {
        let listed = runner
            .output(
                GitCommand::read("ls-files", self.display_path())
                    .args(["ls-files", "-z", "--others", "--exclude-standard"])
                    .literal_paths([path]),
            )
            .await?;
        if listed.stdout.is_empty() {
            return Ok(None);
        }

        // The whole file is the patch, so a file past the guard is a patch past it too, and
        // holding one to be told it is too large to show is the thing the guard exists to
        // avoid: a 300 MB log file dropped into a repository took the window from 190 MB to
        // 485 MB on a single click. The size is asked of the filesystem before git is run.
        if options.guard_large && self.past_the_guard(path) {
            return self.oversized(runner, path).await.map(Some);
        }

        // "/dev/null" is a literal git recognises on every platform it builds for, not a path
        // it opens, so this works on Windows too.
        let out = runner
            .output_allowing(
                GitCommand::status("diff", self.display_path())
                    .arg("diff")
                    .arg("--no-index")
                    .args(options.flags())
                    .args(["--", "/dev/null"])
                    .arg(path),
                &[1],
            )
            .await?;

        let binary = bstr::ByteSlice::find(out.stdout.as_slice(), b"\nBinary files ").is_some();
        let mut file = crate::diff::FileDiff {
            path: path.into(),
            old_path: None,
            change: crate::diff::FileChange::Added,
            binary,
            added: None,
            removed: None,
            hunks: Vec::new(),
            mode: None,
            too_large: false,
        };
        crate::diff::apply_patch(std::slice::from_mut(&mut file), &out.stdout, options)?;
        if !binary {
            let added = file
                .hunks
                .iter()
                .flat_map(|h| h.lines.iter())
                .filter(|l| l.kind == crate::diff::LineKind::Add)
                .count();
            file.added = Some(u32::try_from(added).unwrap_or(u32::MAX));
            file.removed = Some(0);
        }
        Ok(Some(file))
    }

    /// Diffs one commit against its first parent, optionally limited to `paths`.
    ///
    /// Same three invocations and the same reasoning as [`RepoLocation::diff`], against
    /// `diff-tree` rather than the worktree. `--root` is what makes the initial commit show
    /// its contents instead of nothing.
    ///
    /// The merge flag is `--diff-merges=first-parent`, not `-m --first-parent`: on `diff-tree`
    /// the latter emits a diff against *every* parent one after another, so a merge listed the
    /// union of both sides — every file the branch touched plus every file the mainline
    /// touched since it forked. `--first-parent` is a revision-walking option there and does
    /// not narrow `-m`.
    ///
    /// # Errors
    /// Propagates git failures and [`CoralError::Protocol`] if the output does not parse.
    pub async fn commit_diff(
        &self,
        runner: &GitRunner,
        rev: &str,
        paths: &[&str],
        options: crate::diff::DiffOptions,
    ) -> Result<Vec<crate::diff::FileDiff>, CoralError> {
        // `--diff-merges=first-parent` and `--root` belong to the one-commit form only: they
        // say how to find something to diff against, and a pair of commits already has one.
        self.tree_diff(
            runner,
            &["--diff-merges=first-parent", "--root"],
            &[rev],
            paths,
            options,
        )
        .await
    }

    /// Diffs one commit against another, optionally limited to `paths`.
    ///
    /// Trees, not the walk between them, so two commits on different branches compare as
    /// readily as two on the same one.
    ///
    /// # Errors
    /// Propagates git failures and [`CoralError::Protocol`] if the output does not parse.
    pub async fn compare_diff(
        &self,
        runner: &GitRunner,
        from: &str,
        to: &str,
        paths: &[&str],
        options: crate::diff::DiffOptions,
    ) -> Result<Vec<crate::diff::FileDiff>, CoralError> {
        self.tree_diff(runner, &[], &[from, to], paths, options)
            .await
    }

    /// The three invocations both tree diffs are built from.
    async fn tree_diff(
        &self,
        runner: &GitRunner,
        mode: &[&str],
        revs: &[&str],
        paths: &[&str],
        options: crate::diff::DiffOptions,
    ) -> Result<Vec<crate::diff::FileDiff>, CoralError> {
        let base = |args: &[&str]| {
            GitCommand::read("diff-tree", self.display_path())
                .args(["diff-tree", "-r", "-M", "--no-commit-id"])
                .args(mode)
                .args(args)
                .arg("--end-of-options")
                .args(revs)
                .literal_paths(paths)
        };

        let numstat = runner.output(base(&["-z", "--numstat"])).await?;
        let mut files = crate::diff::parse_numstat(&numstat.stdout)?;
        if files.is_empty() {
            return Ok(files);
        }

        let names = runner.output(base(&["-z", "--name-status"])).await?;
        crate::diff::apply_name_status(&mut files, &names.stdout)?;

        let patch = runner.output(base(&options.flags())).await?;
        crate::diff::apply_patch(&mut files, &patch.stdout, options)?;
        crate::diff::recount(&mut files, options);
        Ok(files)
    }

    /// The staged change as git prints it, for something to read rather than to apply: renames
    /// found, no colour, and no external diff program standing in for git's own.
    ///
    /// # Errors
    /// Propagates git failures.
    pub async fn staged_patch(&self, runner: &GitRunner) -> Result<String, CoralError> {
        let out = runner
            .output(GitCommand::read("diff", self.display_path()).args([
                "diff",
                "--cached",
                "--find-renames",
                "--no-color",
                "--no-ext-diff",
            ]))
            .await?;
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    /// Reads commit history, optionally narrowed by [`crate::history::LogQuery`].
    ///
    /// # Errors
    /// Propagates git failures and [`CoralError::Protocol`] if the output does not parse.
    pub async fn log(
        &self,
        runner: &GitRunner,
        q: &crate::history::LogQuery,
    ) -> Result<Vec<crate::commit::Commit>, CoralError> {
        let mut cmd = GitCommand::read("log", self.display_path())
            .arg("log")
            .arg("-z")
            .arg(format!("--format={}", crate::history::FORMAT));

        if let Some(n) = q.limit {
            cmd = cmd.arg(format!("--max-count={n}"));
        }
        if let Some(a) = &q.author {
            cmd = cmd.arg(format!("--author={a}"));
        }
        if let Some(g) = &q.grep {
            cmd = cmd.args(["--grep", g]).arg("--fixed-strings");
        }
        if let Some(s) = &q.pickaxe {
            cmd = cmd.arg(format!("-S{s}"));
        }
        // --follow needs exactly one pathspec and must precede it.
        if q.follow && q.path.is_some() {
            cmd = cmd.arg("--follow");
        }
        cmd = cmd
            .arg("--end-of-options")
            .arg(q.rev.as_deref().unwrap_or("HEAD"));
        if let Some(p) = &q.path {
            cmd = cmd.literal_paths([p]);
        }

        let out = runner.output(cmd).await?;
        crate::history::parse(&out.stdout)
    }

    /// The commits that changed lines `from` to `to` of `path` as it stands at `rev`, newest
    /// first, followed back across renames and moves the way `git log -L` follows them.
    ///
    /// Two reads rather than one. `-L` prints each commit's piece of the patch whatever the
    /// format, and whether `--no-patch` silences it has varied between git versions, so the
    /// first read takes nothing from each record but its object id and the second reads the
    /// commits through the ordinary history format.
    /// <https://git-scm.com/docs/git-log#Documentation/git-log.txt--Lltstartgtltendgtltfilegt>
    ///
    /// # Errors
    /// [`CoralError::Refused`] for a range that does not start at 1 or ends before it starts,
    /// and git's own refusal for a range past the end of the file.
    pub async fn line_history(
        &self,
        runner: &GitRunner,
        rev: &str,
        path: &str,
        lines: (u32, u32),
        limit: u64,
    ) -> Result<Vec<crate::commit::Commit>, CoralError> {
        let (from, to) = lines;
        if from == 0 || to < from {
            return Err(CoralError::Refused {
                label: "read the history of those lines",
                detail: format!("lines {from} to {to} are not a range of the file"),
            });
        }
        let out = runner
            .output(
                GitCommand::read("log", self.display_path())
                    .arg("log")
                    .arg(format!("-L{from},{to}:{path}"))
                    .args(["--no-patch", "--format=%x1e%H"])
                    .arg(format!("--max-count={limit}"))
                    .arg("--end-of-options")
                    .arg(rev),
            )
            .await?;
        let oids: Vec<String> = out
            .stdout
            .split(|b| *b == 0x1e)
            .filter_map(|record| {
                // 40 hex digits, or 64 in a SHA-256 repository; whatever follows is patch.
                let len = record.iter().take_while(|b| b.is_ascii_hexdigit()).count();
                (len >= 40).then(|| String::from_utf8_lossy(&record[..len]).into_owned())
            })
            .collect();
        if oids.is_empty() {
            return Ok(Vec::new());
        }
        let out = runner
            .output(
                GitCommand::read("log", self.display_path())
                    .args(["log", "-z", "--no-walk=unsorted"])
                    .arg(format!("--format={}", crate::history::FORMAT))
                    .args(&oids),
            )
            .await?;
        crate::history::parse(&out.stdout)
    }

    /// Commits whose message, author or object id matches `query`.
    ///
    /// Three passes rather than one, because git ANDs `--author` with `--grep` and there is no
    /// flag that ORs them: a search for a name would otherwise find nothing unless the name
    /// were also in the message. An abbreviated object id is resolved first and put at the
    /// front, since someone who pastes a hash means that commit and not a commit that mentions
    /// it.
    ///
    /// Every ref, not just HEAD: the graph shows every branch, so a search that did not would
    /// report nothing for a commit plainly on screen.
    ///
    /// The qualifiers [`crate::search::Search`] reads narrow every pass. With nothing but
    /// qualifiers, the answer is every commit they let through.
    ///
    /// # Errors
    /// Propagates git failures, and refuses a qualifier it cannot read. A query that resolves
    /// to nothing is not an error.
    pub async fn search_commits(
        &self,
        runner: &GitRunner,
        query: &str,
        limit: u64,
    ) -> Result<Vec<String>, CoralError> {
        let search = crate::search::Search::parse(query)?;
        let narrow = search.log_args();
        let query = search.text.as_str();
        if query.is_empty() {
            if narrow.is_empty() {
                return Ok(Vec::new());
            }
            return self.commits(runner, &narrow, limit).await;
        }

        // Together rather than one after the other. Each pass is a walk of every commit in
        // the repository — eleven seconds on the kernel — and run in sequence the window sat
        // on "searching…" for the sum of them.
        let (by_message, by_author, by_path) = tokio::try_join!(
            self.matching(runner, "--grep", query, &narrow, limit),
            self.matching(runner, "--author", query, &narrow, limit),
            self.touching_path(runner, query, &narrow, limit),
        )?;

        let mut passes = Vec::new();
        // A hash names one commit; a qualifier beside it is asking something else.
        if !search.is_qualified() && crate::history::looks_like_an_oid(query) {
            passes.push(self.resolve_oid(runner, query).await);
        }
        passes.push(by_message);
        passes.push(by_author);
        passes.push(by_path);

        let mut out = crate::history::merged(&passes);
        out.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
        Ok(out)
    }

    /// The commit an abbreviation names, or nothing when it names none.
    async fn resolve_oid(&self, runner: &GitRunner, query: &str) -> Vec<String> {
        let out = runner
            .output(
                GitCommand::read("rev-parse", self.display_path())
                    .args(["rev-parse", "--verify", "--quiet"])
                    .arg(format!("{query}^{{commit}}")),
            )
            .await;
        match out {
            // Exit 1 with no output is how `--quiet` says the revision is unknown, which is
            // the ordinary answer for a half-typed hash rather than a failure.
            Err(_) => Vec::new(),
            Ok(found) => String::from_utf8_lossy(&found.stdout)
                .split_whitespace()
                .map(str::to_owned)
                .collect(),
        }
    }

    /// Commits that touched a file whose path holds `query`.
    ///
    /// A pathspec rather than `-S`. The two answer different questions and only one of them is
    /// the question a filter is asked: `-S` searches the *content* of every diff for a string,
    /// which on a repository of any size is minutes of work and returns every commit that
    /// happened to add or remove the word. What people mean by searching for `sidebar` is
    /// "which commits touched that file", and a pathspec answers it from the same index the
    /// walk already uses.
    ///
    /// `:(icase)` matches the way the other two passes do, and the `*` on each side means the
    /// query can be any part of the path rather than a whole one. A query carrying pathspec
    /// magic of its own is matched as the pattern it looks like, which is the ordinary risk of
    /// a glob and never worse than finding nothing.
    async fn touching_path(
        &self,
        runner: &GitRunner,
        query: &str,
        narrow: &[String],
        limit: u64,
    ) -> Result<Vec<String>, CoralError> {
        let out = runner
            .output(
                GitCommand::read("log", self.display_path())
                    .args([
                        "log",
                        "--exclude=refs/notes/*",
                        "--all",
                        "--format=%H",
                        "-i",
                    ])
                    .arg(format!("--max-count={limit}"))
                    .args(narrow)
                    .arg("--")
                    .arg(format!(":(icase)*{query}*")),
            )
            .await?;
        Ok(String::from_utf8_lossy(&out.stdout)
            .split_whitespace()
            .map(str::to_owned)
            .collect())
    }

    async fn matching(
        &self,
        runner: &GitRunner,
        field: &str,
        query: &str,
        narrow: &[String],
        limit: u64,
    ) -> Result<Vec<String>, CoralError> {
        // `--fixed-strings` reaches only --grep and --author; `-i` reaches `code:` as well,
        // which is why a search with nothing but qualifiers asks for it too.
        let out = runner
            .output(
                GitCommand::read("log", self.display_path())
                    .args([
                        "log",
                        "--exclude=refs/notes/*",
                        "--all",
                        "--format=%H",
                        "--fixed-strings",
                        "-i",
                    ])
                    .arg(format!("--max-count={limit}"))
                    .arg(format!("{field}={query}"))
                    .args(narrow),
            )
            .await?;
        Ok(String::from_utf8_lossy(&out.stdout)
            .split_whitespace()
            .map(str::to_owned)
            .collect())
    }

    /// Every commit the qualifiers let through, newest first.
    ///
    /// Ignoring case, like every other pass: the find box is one box, and `code:Render` must
    /// not find less on its own than beside a word.
    async fn commits(
        &self,
        runner: &GitRunner,
        narrow: &[String],
        limit: u64,
    ) -> Result<Vec<String>, CoralError> {
        let out = runner
            .output(
                GitCommand::read("log", self.display_path())
                    .args([
                        "log",
                        "--exclude=refs/notes/*",
                        "--all",
                        "--format=%H",
                        "-i",
                    ])
                    .arg(format!("--max-count={limit}"))
                    .args(narrow),
            )
            .await?;
        Ok(String::from_utf8_lossy(&out.stdout)
            .split_whitespace()
            .map(str::to_owned)
            .collect())
    }

    /// Every file the repository holds at one revision, in git's own order.
    ///
    /// For the panel that lists a commit's files: what changed is the usual question, but
    /// "what was there" is the other one, and it cannot be answered from a diff.
    ///
    /// # Errors
    /// Propagates git failures, including an unknown revision.
    pub async fn tree_files(
        &self,
        runner: &GitRunner,
        rev: &str,
    ) -> Result<Vec<String>, CoralError> {
        let out = runner
            .output(
                GitCommand::read("ls-tree", self.display_path())
                    .args(["ls-tree", "-r", "--name-only", "-z"])
                    .arg(rev),
            )
            .await?;
        // NUL-separated, because a path may hold anything a byte can and git quotes it
        // otherwise.
        Ok(out
            .stdout
            .split(|b| *b == 0)
            .filter(|p| !p.is_empty())
            .map(|p| String::from_utf8_lossy(p).into_owned())
            .collect())
    }

    /// One file's contents at one revision.
    ///
    /// Wanted by the blame view, which has chunks of lines attributed to commits and needs the
    /// lines themselves to put beside them. Read at the same revision the blame was taken at,
    /// or the two would not line up.
    ///
    /// # Errors
    /// [`CoralError::Refused`] for a file over [`crate::blob::LIMIT`], and git failures,
    /// including an unknown path at that revision.
    pub async fn file_at(
        &self,
        runner: &GitRunner,
        rev: &str,
        path: &str,
        was: Option<&str>,
    ) -> Result<Vec<u8>, CoralError> {
        let named = self.named_at(runner, rev, path, was).await?;
        // Measured first, because `show` reads whatever it is asked for into memory. A path the
        // revision lacks fails here too, and is left to `show` to name in git's own words.
        if let Ok(size) = self.measure(runner, &format!("{rev}:{named}")).await {
            crate::blob::too_large(size)?;
        }
        let out = runner
            .output(
                GitCommand::read("show", self.display_path())
                    .arg("show")
                    .arg(format!("{rev}:{named}")),
            )
            .await?;
        Ok(out.stdout)
    }

    /// Which of the two names the file goes by at `rev`.
    ///
    /// The current one unless the revision predates the rename, which is the case a reader
    /// reaches by stepping back through a file's history.
    async fn named_at<'a>(
        &self,
        runner: &GitRunner,
        rev: &str,
        path: &'a str,
        was: Option<&'a str>,
    ) -> Result<&'a str, CoralError> {
        match was {
            Some(old) if old != path && !self.holds_path(runner, rev, path).await? => Ok(old),
            _ => Ok(path),
        }
    }

    /// Whether `rev` has a blob at `path`.
    ///
    /// `rev-parse --verify --quiet` answers with an exit code and nothing on stdout, and the
    /// runner treats a non-zero exit as an error, so the absence is read from the output being
    /// empty rather than from the failure.
    async fn holds_path(
        &self,
        runner: &GitRunner,
        rev: &str,
        path: &str,
    ) -> Result<bool, CoralError> {
        let out = runner
            .output(
                GitCommand::read("cat-file", self.display_path())
                    .args(["cat-file", "-t"])
                    .arg(format!("{rev}:{path}")),
            )
            .await;
        Ok(out.is_ok())
    }

    /// Attributes each line of a file to the commit that last changed it.
    ///
    /// Streams rather than buffers: `--incremental` emits chunks as it resolves them, which is
    /// what lets the UI paint a long file progressively.
    ///
    /// `was` is the name the file had before a rename, when the caller knows of one. Blame
    /// takes one path and one revision, and at a revision from before the rename the current
    /// name is not in the tree: reading a file's history and stepping back through it answered
    /// "no such path <current name> in <forty characters>" as soon as the reader asked who
    /// wrote a line.
    ///
    /// # Errors
    /// [`CoralError::Refused`] for a revision spelled like an option; otherwise propagates git
    /// failures and [`CoralError::Protocol`] on malformed output.
    pub async fn blame(
        &self,
        runner: &GitRunner,
        rev: &str,
        path: &str,
        was: Option<&str>,
        listed: crate::blame::ListedCommits,
    ) -> Result<crate::blame::Blame, CoralError> {
        // Refused rather than put after `--end-of-options`, which blame cannot take here: past
        // it, the `--` that keeps the path a path is read as one more revision. Read as an
        // option, `--contents=<file>` blamed that file's lines as these.
        if rev.starts_with('-') {
            return Err(CoralError::Refused {
                label: "blame",
                detail: format!("{rev} is not a revision: git would read it as an option"),
            });
        }
        let named = self.named_at(runner, rev, path, was).await?;
        let (skips, skipping) = self.skips(runner, listed).await?;
        let cmd = GitCommand::read("blame", self.display_path())
            .args(["blame", "--porcelain", "--incremental"])
            .args(skips)
            .args([rev, "--"])
            .arg(named);

        let mut parser = crate::blame::BlameParser::default();
        runner
            .stream(cmd, b'\n', |line| {
                parser.push(line)?;
                Ok(crate::process::Sink::Continue)
            })
            .await?;
        let mut blame = parser.finish();
        blame.skipping = skipping;
        Ok(blame)
    }

    /// Stages whole paths.
    ///
    /// # Errors
    /// Propagates git failures.
    pub async fn stage(&self, runner: &GitRunner, paths: &[&str]) -> Result<(), CoralError> {
        let cmd = GitCommand::write("add", self.display_path())
            .args(["add", "--all"])
            .literal_paths(paths);
        runner.output(cmd).await.map(|_| ())
    }

    /// Unstages whole paths, leaving the worktree alone.
    ///
    /// # Errors
    /// Propagates git failures.
    pub async fn unstage(&self, runner: &GitRunner, paths: &[&str]) -> Result<(), CoralError> {
        // `restore --staged` needs a source; without a commit there is nothing to restore
        // from, so an unborn HEAD uses `rm --cached` instead.
        let unborn = matches!(self.head(runner).await?, Head::Unborn { .. });
        let cmd = if unborn {
            GitCommand::write("rm", self.display_path())
                .args(["rm", "--cached", "-r", "--quiet"])
                .literal_paths(paths)
        } else {
            GitCommand::write("restore", self.display_path())
                .args(["restore", "--staged"])
                .literal_paths(paths)
        };
        runner.output(cmd).await.map(|_| ())
    }

    /// Takes `paths` out of the index and leaves them on disk, which git then lists as
    /// untracked: the next commit records them as deleted.
    ///
    /// # Errors
    /// Propagates git failures, including a path git does not track.
    pub async fn untrack(&self, runner: &GitRunner, paths: &[&str]) -> Result<(), CoralError> {
        let cmd = GitCommand::write("rm", self.display_path())
            .args(["rm", "--cached", "-r", "--quiet"])
            .literal_paths(paths);
        runner.output(cmd).await.map(|_| ())
    }

    /// Throws away worktree changes to `paths`. Staged content is left in the index.
    ///
    /// # Errors
    /// Propagates git failures.
    pub async fn discard(&self, runner: &GitRunner, paths: &[&str]) -> Result<(), CoralError> {
        let cmd = GitCommand::write("restore", self.display_path())
            .args(["restore", "--worktree"])
            .literal_paths(paths);
        runner.output(cmd).await.map(|_| ())
    }

    /// Puts `paths` back to what HEAD holds, in the index and in the working tree.
    ///
    /// What a client means by "discard", and deliberately not what [`discard`](Self::discard)
    /// does: leaving the index alone would put back a file the user had already staged, and
    /// the panel offers one button rather than two. A path staged as new is not in HEAD at
    /// all, so this unstages it and removes it, which is the same answer.
    ///
    /// Untracked paths must not be passed here. git refuses the whole invocation for one
    /// pathspec it does not know, so a single new file would stop the rest being discarded.
    ///
    /// # Errors
    /// Propagates git failures.
    pub async fn restore_from_head(
        &self,
        runner: &GitRunner,
        paths: &[&str],
    ) -> Result<(), CoralError> {
        if paths.is_empty() {
            return Ok(());
        }
        // Before the first commit there is no HEAD to restore from, and every file in the
        // index is new: back to HEAD is gone, which is what `rm --force` does to one.
        let cmd = if matches!(self.head(runner).await?, Head::Unborn { .. }) {
            GitCommand::write("rm", self.display_path())
                .args(["rm", "--force", "--quiet", "-r"])
                .literal_paths(paths)
        } else {
            GitCommand::write("restore", self.display_path())
                .args(["restore", "--source=HEAD", "--staged", "--worktree"])
                .literal_paths(paths)
        };
        runner.output(cmd).await.map(|_| ())
    }

    /// Writes `paths` into the working tree as they are at `rev`, leaving the index alone.
    ///
    /// Only the working copy: what is taken reads as an ordinary change, to look at and stage
    /// or not, rather than as something already decided. A path `rev` does not have is removed.
    ///
    /// # Errors
    /// Propagates git failures, including an unknown revision.
    pub async fn restore_from(
        &self,
        runner: &GitRunner,
        rev: &str,
        paths: &[&str],
    ) -> Result<(), CoralError> {
        if paths.is_empty() {
            return Ok(());
        }
        let cmd = GitCommand::write("restore", self.display_path())
            .arg("restore")
            .arg(format!("--source={rev}"))
            .arg("--worktree")
            .literal_paths(paths);
        runner.output(cmd).await.map(|_| ())
    }

    /// Writes `paths` into the working tree as stash `index` has them, leaving the index alone:
    /// from the entry what was tracked when it was stashed, from its untracked part what was
    /// new, and a folder from both. A file the stash deleted is removed, as one a commit
    /// deleted is.
    ///
    /// `git stash -u` records untracked files in a commit of their own, so a file that was new
    /// is nowhere in the entry's tree, and restored from there it would be deleted instead; so
    /// would a path the stash never had, a file committed since with its edits.
    ///
    /// # Errors
    /// [`CoralError::Refused`] for a path the stash never had, before anything is written;
    /// otherwise propagates git failures.
    pub async fn restore_from_stash(
        &self,
        runner: &GitRunner,
        index: usize,
        paths: &[&str],
    ) -> Result<(), CoralError> {
        let entry = format!("stash@{{{index}}}");
        let untracked = format!("{entry}^3");
        let mut tracked_part = Vec::new();
        let mut untracked_part = Vec::new();
        for &path in paths {
            let in_entry = self.has_path(runner, &entry, path).await?;
            let in_untracked = self.has_path(runner, &untracked, path).await?;
            let deleted = !(in_entry || in_untracked)
                && self.has_path(runner, &format!("{entry}^1"), path).await?;
            if !(in_entry || in_untracked || deleted) {
                return Err(CoralError::Refused {
                    label: "take files",
                    detail: format!("{entry} never had {path}"),
                });
            }
            if in_entry || deleted {
                tracked_part.push(path);
            }
            if in_untracked {
                untracked_part.push(path);
            }
        }
        self.restore_from(runner, &entry, &tracked_part).await?;
        self.overlay_from(runner, &untracked, &untracked_part).await
    }

    async fn has_path(
        &self,
        runner: &GitRunner,
        rev: &str,
        path: &str,
    ) -> Result<bool, CoralError> {
        // `rev:` alone is the whole tree; `rev:.` names nothing.
        let path = if path == "." { "" } else { path };
        let has = GitCommand::read("cat-file", self.display_path())
            .args(["cat-file", "-e"])
            .arg(format!("{rev}:{path}"));
        Ok(runner.output_allowing(has, &[1, 128]).await?.code == 0)
    }

    // Overlaid: a stash's untracked part holds only what was new, and restored as a whole folder
    // without, every tracked file beside those went.
    async fn overlay_from(
        &self,
        runner: &GitRunner,
        rev: &str,
        paths: &[&str],
    ) -> Result<(), CoralError> {
        if paths.is_empty() {
            return Ok(());
        }
        let cmd = GitCommand::write("restore", self.display_path())
            .arg("restore")
            .arg(format!("--source={rev}"))
            .args(["--worktree", "--overlay"])
            .literal_paths(paths);
        runner.output(cmd).await.map(|_| ())
    }

    /// Removes tracked `paths` from the working tree, staging the deletion.
    ///
    /// `git rm -f`, so the file goes and the index is told: anything less leaves a deletion
    /// half-done, sitting in the panel as a change nobody asked for. Untracked paths are not
    /// git's to remove and go through [`remove_untracked`](Self::remove_untracked).
    ///
    /// # Errors
    /// Propagates git failures.
    pub async fn delete_tracked(
        &self,
        runner: &GitRunner,
        paths: &[&str],
    ) -> Result<(), CoralError> {
        if paths.is_empty() {
            return Ok(());
        }
        let cmd = GitCommand::write("rm", self.display_path())
            .args(["rm", "--force"])
            .literal_paths(paths);
        runner.output(cmd).await.map(|_| ())
    }

    /// Deletes untracked files and directories under `paths`.
    ///
    /// Never `-x`: ignored paths are build output, caches and editor state that the user did
    /// not put there and is not being asked about. Always with explicit paths, so there is no
    /// invocation of this that means "everything".
    ///
    /// # Errors
    /// Propagates git failures.
    pub async fn remove_untracked(
        &self,
        runner: &GitRunner,
        paths: &[&str],
    ) -> Result<(), CoralError> {
        if paths.is_empty() {
            return Ok(());
        }
        let cmd = GitCommand::write("clean", self.display_path())
            .args(["clean", "--force", "-d"])
            .literal_paths(paths);
        runner.output(cmd).await.map(|_| ())
    }

    /// Applies a generated patch to the index, for hunk and line staging.
    ///
    /// # Errors
    /// Propagates git failures; a patch that does not apply surfaces as
    /// [`CoralError::GitExit`] carrying git's own explanation.
    pub async fn apply_to_index(
        &self,
        runner: &GitRunner,
        patch: &bstr::BString,
        direction: crate::index::Direction,
    ) -> Result<(), CoralError> {
        if crate::index::is_empty_patch(patch) {
            return Ok(());
        }
        let cmd = GitCommand::write("apply", self.display_path())
            .args(crate::index::apply_args(direction))
            .stdin_bytes(patch.to_vec());
        runner.output(cmd).await.map(|_| ())
    }

    /// Gathers everything `coral open` reports.
    ///
    /// # Errors
    /// Propagates git failures from the HEAD lookup.
    pub async fn info(&self, runner: &GitRunner) -> Result<RepoInfo, CoralError> {
        Ok(RepoInfo {
            path: self.display_path().to_path_buf(),
            git_dir: self.git_dir.clone(),
            common_dir: self.common_dir.clone(),
            is_bare: self.is_bare,
            git_version: runner.version(),
            head: self.head(runner).await?,
            state: self.op_state(),
            commit_graph: self.has_commit_graph(),
            shallow: self.common_dir.join("shallow").exists(),
        })
    }
}

fn next_line<'a>(
    lines: &mut std::str::Lines<'a>,
    field: &'static str,
) -> Result<&'a str, CoralError> {
    lines.next().ok_or(CoralError::Protocol {
        label: "rev-parse",
        detail: format!("missing {field} in output"),
    })
}
