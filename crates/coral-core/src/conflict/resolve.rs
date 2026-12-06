use std::collections::HashMap;

use bstr::{BString, ByteSlice};

use super::blocks::Take;
use crate::error::CoralError;
use crate::process::{GitCommand, GitRunner};
use crate::repo::RepoLocation;
use crate::status::ConflictKind;

/// One file needing a decision.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "types.ts"))]
#[serde(rename_all = "camelCase")]
pub struct ConflictedFile {
    pub path: String,
    pub kind: ConflictKind,
    /// Why there is nothing to pick between, when there is nothing. `None` is the ordinary
    /// text file, settled region by region.
    pub whole: Option<Whole>,
    /// One side deleted the file, so keeping or deleting is the only meaningful choice.
    pub delete_modify: bool,
    /// rerere has resolved it the way it was resolved before. The file on disk holds that
    /// answer and the index still holds the conflict, so the stages are not what to show.
    pub recorded: bool,
}

/// Why a conflicted path has no lines of its own to choose between.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "types.ts"))]
#[serde(rename_all = "snake_case")]
pub enum Whole {
    /// A NUL byte in the first 8000 bytes, which is git's own rule.
    Binary,
    /// Git LFS holds it, so the repository has a pointer of a few lines rather than the file.
    Lfs,
    /// A submodule: the two sides are commits.
    Submodule,
    /// A symlink: each side points somewhere, and the file it points at is not the answer.
    Symlink,
    /// Too big to lay out as lines, whatever it holds.
    TooLarge,
}

impl ConflictedFile {
    /// True when the file can be resolved block by block rather than only wholesale.
    #[must_use]
    pub const fn supports_blocks(&self) -> bool {
        self.whole.is_none() && !self.delete_modify
    }
}

/// How to resolve one file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resolution {
    /// Take stage 2 wholesale.
    TakeOurs,
    /// Take stage 3 wholesale.
    TakeTheirs,
    /// Remove the file.
    Delete,
    /// Write this exact content, which is what the merge tool's editable output produces.
    Content(BString),
    /// The file as it stands in the working tree, which is what rerere wrote there.
    Kept,
}

/// The mode git gives a submodule's entry: its object is a commit.
const GITLINK: &str = "160000";
/// The mode git gives a symlink: its object is the path pointed at.
const SYMLINK: &str = "120000";

/// What the index records for one stage of a conflicted path.
pub(super) struct Staged {
    mode: String,
    pub(super) oid: String,
    stage: u8,
}

impl Staged {
    /// Reads one `git ls-files -u -z` record, `<mode> <oid> <stage>\t<path>`, if it is the
    /// stage asked for.
    fn parse(record: &[u8], stage: u8) -> Option<Self> {
        let (_, staged) = Self::listed(record)?;
        (staged.stage == stage).then_some(staged)
    }

    /// The same record read whole: the path it is about, and what is in it.
    fn listed(record: &[u8]) -> Option<(String, Self)> {
        let (meta, path) = record.split_once_str("\t")?;
        let mut parts = meta.split_str(" ");
        let mode = parts.next()?;
        let oid = parts.next()?;
        let stage = *parts.next()?.first()?;
        Some((
            String::from_utf8_lossy(path).into_owned(),
            Self {
                mode: String::from_utf8_lossy(mode).into_owned(),
                oid: String::from_utf8_lossy(oid).into_owned(),
                stage,
            },
        ))
    }
}

/// Why a conflicted path has nothing to pick between, as far as the index alone can say.
///
/// Ordered by what the person is looking at: a submodule and a symlink are not files at all,
/// an LFS path holds a pointer rather than the file, and anything past the size a patch is
/// shown at is not something to lay out as lines whatever it holds. Binary is left to the
/// caller, because answering that one means reading the stages.
fn from_index(
    submodule: bool,
    stages: &[Staged],
    lfs: bool,
    sizes: &HashMap<String, u64>,
) -> Option<Whole> {
    if submodule {
        return Some(Whole::Submodule);
    }
    if stages.iter().any(|s| s.mode == SYMLINK) {
        return Some(Whole::Symlink);
    }
    if lfs {
        return Some(Whole::Lfs);
    }
    let too_large = stages.iter().any(|s| {
        sizes
            .get(&s.oid)
            .is_some_and(|n| *n > crate::diff::LARGE_PATCH_BYTES as u64)
    });
    too_large.then_some(Whole::TooLarge)
}

// A `.git` folder anywhere below the folder's own, a repository whose history is nowhere else.
fn nests_a_repository(folder: &std::path::Path) -> bool {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return false;
    };
    entries.flatten().any(|entry| {
        entry.file_type().is_ok_and(|kind| kind.is_dir())
            && entry.file_name() != ".git"
            && holds_a_repository(&entry.path())
    })
}

// A `.git` folder anywhere inside, or a bare repository, which has none. Links in it are not
// followed, as removing the folder takes a link alone.
fn holds_a_repository(folder: &std::path::Path) -> bool {
    if is_bare(folder) {
        return true;
    }
    let Ok(entries) = std::fs::read_dir(folder) else {
        return false;
    };
    entries.flatten().any(|entry| {
        entry.file_type().is_ok_and(|kind| kind.is_dir())
            && (entry.file_name() == ".git" || holds_a_repository(&entry.path()))
    })
}

// What git looks for in a repository's own folder (setup.c, `is_git_directory`).
fn is_bare(folder: &std::path::Path) -> bool {
    folder.join("HEAD").is_file() && folder.join("objects").is_dir() && folder.join("refs").is_dir()
}

// git opens a submodule's folder that is a link through it: `git rm` empties the folder it
// points at, a work tree elsewhere with its `.git` (dir.c, `remove_dir_recursively`), and a
// side checked out moves that repository's HEAD before `git add` records the link itself. A
// folder above it that is a link leads elsewhere as well.
fn refuse_a_link(top: &std::path::Path, path: &str, what: &str) -> Result<(), CoralError> {
    let mut at = top.to_path_buf();
    for part in std::path::Path::new(path).components() {
        at.push(part);
        if std::fs::symlink_metadata(&at).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(CoralError::Refused {
                label: "resolve",
                detail: format!(
                    "{path} is reached through a link to a folder elsewhere, which {what}"
                ),
            });
        }
    }
    Ok(())
}

impl RepoLocation {
    /// Lists the files still needing a decision.
    ///
    /// # Errors
    /// Propagates git failures.
    pub async fn conflicts(&self, runner: &GitRunner) -> Result<Vec<ConflictedFile>, CoralError> {
        let status = self.status(runner).await?;
        let paths: Vec<String> = status.conflicted().map(|e| e.path.to_string()).collect();
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        let lfs = self
            .in_lfs(runner, paths.iter().map(String::as_bytes))
            .await?;
        let stages = self.unmerged(runner, &paths).await?;
        let sizes = self.sizes(runner, &stages).await?;
        let remaining = self.rerere_remaining(runner).await?;

        let mut out = Vec::new();
        for entry in status.conflicted() {
            let path = entry.path.to_string();
            let kind = entry.conflict.unwrap_or(ConflictKind::BothModified);
            let delete_modify = matches!(
                kind,
                ConflictKind::DeletedByUs | ConflictKind::DeletedByThem | ConflictKind::BothDeleted
            );
            let mine = stages.get(&path).map_or(&[][..], Vec::as_slice);
            let whole = match from_index(entry.submodule, mine, lfs.contains(&path), &sizes) {
                Some(reason) => Some(reason),
                // One of the two sides has nothing in it, so there is nothing to read either.
                None if delete_modify => None,
                None => self
                    .stage_is_binary(runner, &path)
                    .await
                    .then_some(Whole::Binary),
            };
            // rerere only records text conflicts both sides made, so nothing else can have been
            // resolved by it, whatever `remaining` leaves out.
            let recorded = whole.is_none()
                && matches!(kind, ConflictKind::BothModified | ConflictKind::BothAdded)
                && remaining.as_ref().is_some_and(|r| !r.contains(&path));
            out.push(ConflictedFile {
                path,
                kind,
                whole,
                delete_modify,
                recorded,
            });
        }
        Ok(out)
    }

    /// The unmerged index for these paths: every stage git holds, with its mode and object.
    ///
    /// One read for all of them, narrowed to the paths asked about so git is not made to walk
    /// a 96,000-file index to answer about three.
    pub(super) async fn unmerged(
        &self,
        runner: &GitRunner,
        paths: &[String],
    ) -> Result<HashMap<String, Vec<Staged>>, CoralError> {
        let out = runner
            .output(
                GitCommand::read("ls-files", self.display_path())
                    .args(["ls-files", "-u", "-z"])
                    .literal_paths(paths),
            )
            .await?;

        let mut held: HashMap<String, Vec<Staged>> = HashMap::new();
        for record in out.stdout.split(|b| *b == 0) {
            if let Some((path, staged)) = Staged::listed(record) {
                held.entry(path).or_default().push(staged);
            }
        }
        Ok(held)
    }

    /// How big each of those objects is.
    ///
    /// Asked before any of them is read, because the answer decides whether to read them at
    /// all: the three stages of a conflicted 120 MB asset were loaded whole and all at once to
    /// look at 8000 bytes of each, and the window held the third of a gigabyte that took.
    pub(super) async fn sizes(
        &self,
        runner: &GitRunner,
        stages: &HashMap<String, Vec<Staged>>,
    ) -> Result<HashMap<String, u64>, CoralError> {
        let mut asked = Vec::new();
        for staged in stages.values().flatten() {
            asked.extend_from_slice(staged.oid.as_bytes());
            asked.push(b'\n');
        }
        if asked.is_empty() {
            return Ok(HashMap::new());
        }
        let out = runner
            .output(
                GitCommand::read("cat-file", self.display_path())
                    .args(["cat-file", "--batch-check"])
                    .stdin_bytes(asked),
            )
            .await?;

        // `<oid> <type> <size>`, and a line git could not answer says `missing` instead.
        Ok(String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|line| {
                let mut fields = line.split(' ');
                let oid = fields.next()?;
                let size = fields.nth(1)?.parse().ok()?;
                Some((oid.to_owned(), size))
            })
            .collect())
    }

    /// Whether a conflicted path's content is binary, judged by git rather than by us.
    async fn stage_is_binary(&self, runner: &GitRunner, path: &str) -> bool {
        let Ok(stages) = self.stage_blobs(runner, path).await else {
            return false;
        };
        // git's own rule: a NUL byte in the first 8000 bytes means binary.
        [stages.ours, stages.theirs, stages.base]
            .into_iter()
            .flatten()
            .any(|b| b.iter().take(8000).any(|c| *c == 0))
    }

    /// Applies a resolution and stages the result.
    ///
    /// # Errors
    /// [`CoralError::Refused`] if the path is not conflicted; otherwise propagates git
    /// failures.
    pub async fn resolve(
        &self,
        runner: &GitRunner,
        path: &str,
        resolution: &Resolution,
    ) -> Result<(), CoralError> {
        let held = self
            .refuse_unless_conflicted(runner, path, resolution)
            .await?;
        match resolution {
            Resolution::Delete => {
                self.refuse_taking_work(runner, path, &held).await?;
                // Without `-f`: git checks no conflicted path for edits but a submodule checked
                // out with work of its own in it (rm.c, check_local_mod), and refuses that one,
                // whose folder `-f` took with the work in it.
                runner
                    .output(
                        GitCommand::write("rm", self.display_path())
                            .args(["rm", "--quiet"])
                            .literal_paths([path]),
                    )
                    .await?;
                return Ok(());
            }
            Resolution::TakeOurs | Resolution::TakeTheirs => {
                let take = if *resolution == Resolution::TakeOurs {
                    Take::Ours
                } else {
                    Take::Theirs
                };
                return self.take_side(runner, path, take).await;
            }
            Resolution::Content(content) => {
                self.write_worktree(path, content)?;
            }
            Resolution::Kept => {}
        }

        runner
            .output(
                GitCommand::write("add", self.display_path())
                    .arg("add")
                    .literal_paths([path]),
            )
            .await?;
        self.checkout_form(runner, path).await;
        Ok(())
    }

    // Deleted, a mistyped path took a file nobody asked about with its edits, and written over
    // or staged, so did what it held. Kept may name a folder, as `git add` does.
    async fn refuse_unless_conflicted(
        &self,
        runner: &GitRunner,
        path: &str,
        resolution: &Resolution,
    ) -> Result<Vec<Staged>, CoralError> {
        let mut held = self.unmerged(runner, &[path.to_owned()]).await?;
        let conflicted = match resolution {
            Resolution::Kept => !held.is_empty(),
            _ => held.contains_key(path),
        };
        if conflicted {
            return Ok(held.remove(path).unwrap_or_default());
        }
        Err(CoralError::Refused {
            label: "resolve",
            detail: format!("{path} is not conflicted"),
        })
    }

    // `git rm` checks a conflicted submodule for work of its own, and moves a repository kept in
    // its folder into ours, through our side's entry alone (rm.c, get_ours_cache_pos): where our
    // side dropped the submodule, the folder went with all of it. Checked here as git checks
    // that entry (submodule.c, bad_to_remove_submodule), a nested repository included.
    async fn refuse_taking_work(
        &self,
        runner: &GitRunner,
        path: &str,
        held: &[Staged],
    ) -> Result<(), CoralError> {
        let (folder, top) = match self.workdir.as_deref() {
            Some(top) if held.iter().any(|s| s.mode == GITLINK) => (top.join(path), top),
            _ => return Ok(()),
        };
        refuse_a_link(top, path, "deleting it would empty")?;
        if std::fs::read_dir(&folder).map_or(true, |mut it| it.next().is_none()) {
            return Ok(());
        }
        let ours = held.iter().any(|s| s.stage == b'2' && s.mode == GITLINK);
        if !self.work_in(runner, &folder, ours).await? {
            return Ok(());
        }
        Err(CoralError::Refused {
            label: "resolve",
            detail: format!(
                "{path} has work or a repository of its own in it, which deleting it would lose"
            ),
        })
    }

    // Whether a submodule's folder holds anything deleting it loses. Where our side kept it,
    // `git rm` checks the submodule's own work and moves a repository kept in the folder into
    // ours first, but skips what the submodule ignores and trusts what it is told is unchanged;
    // with none, it checks nothing at all.
    async fn work_in(
        &self,
        runner: &GitRunner,
        folder: &std::path::Path,
        ours: bool,
    ) -> Result<bool, CoralError> {
        let dot_git = folder.join(".git");
        let own = if ours {
            dot_git.exists()
        } else {
            dot_git.is_file()
        };
        if !own || nests_a_repository(folder) {
            return Ok(true);
        }
        if !ours {
            let status = runner
                .output(GitCommand::read("status", folder).args([
                    "status",
                    "--porcelain",
                    "-uall",
                    "--ignore-submodules=none",
                ]))
                .await?;
            if !status.stdout.is_empty() {
                return Ok(true);
            }
        }
        RepoLocation::discover(runner, folder)
            .await?
            .edited_behind_marks(runner, true)
            .await
    }

    /// Settles a conflicted path on one whole side.
    ///
    /// The index is written first and the file laid down from it, rather than the other way
    /// round. That keeps the mode, so a symlink stays a symlink: writing the stage's bytes
    /// into the worktree made a file out of one, and while the old link was still there it
    /// put the new target inside whatever the old one pointed at — then `git add` recorded the
    /// unchanged link, so the side asked for was not even the side staged.
    async fn take_side(
        &self,
        runner: &GitRunner,
        path: &str,
        take: Take,
    ) -> Result<(), CoralError> {
        let staged = self.staged(runner, path, take).await?;
        if staged.mode == GITLINK {
            return self.take_commit(runner, path, &staged.oid).await;
        }
        runner
            .output(
                GitCommand::write("update-index", self.display_path())
                    .args(["update-index", "--cacheinfo"])
                    .arg(format!("{},{},{path}", staged.mode, staged.oid)),
            )
            .await?;
        self.checkout_form(runner, path).await;
        Ok(())
    }

    /// One stage of a conflicted path as the index itself records it.
    ///
    /// `git checkout --ours` is deliberately not used. During a rebase it means the opposite
    /// of what the user picked, because stage 2 is the branch being rebased onto rather than
    /// their own work; going to the stage directly keeps the caller's choice honest whatever
    /// the operation.
    ///
    /// Read with `ls-files -u` rather than `cat-file`, because the mode is half the answer: a
    /// submodule's stages are commits, and asking for their content gets an error instead of a
    /// file — which is what left a conflicted submodule reporting no content on either side
    /// and offering deletion as the way out of it.
    ///
    /// # Errors
    /// [`CoralError::Refused`] when that side has no stage at all.
    async fn staged(
        &self,
        runner: &GitRunner,
        path: &str,
        take: Take,
    ) -> Result<Staged, CoralError> {
        let wanted = match take {
            Take::Base => b'1',
            Take::Ours => b'2',
            Take::Theirs => b'3',
        };
        let out = runner
            .output(
                GitCommand::read("ls-files", self.display_path())
                    .args(["ls-files", "-u", "-z"])
                    .literal_paths([path]),
            )
            .await?;

        out.stdout
            .split(|b| *b == 0)
            .find_map(|record| Staged::parse(record, wanted))
            .ok_or_else(|| CoralError::Refused {
                label: "resolve",
                detail: format!("{path} has no content on that side; delete it instead"),
            })
    }

    /// Settles a conflicted submodule on one of the two commits.
    ///
    /// The submodule's own checkout moves first, so the directory beside the index agrees with
    /// it and `git add` records exactly what is there. Settling only the index would leave the
    /// superproject calling the submodule modified the moment it was resolved.
    async fn take_commit(
        &self,
        runner: &GitRunner,
        path: &str,
        oid: &str,
    ) -> Result<(), CoralError> {
        refuse_a_link(
            self.display_path(),
            path,
            "taking a side would check out there and record as a link",
        )?;
        runner
            .output(
                GitCommand::write("checkout", self.display_path().join(path))
                    .args(["checkout", "--quiet", "--detach"])
                    // As a commit: a branch there named as the id is spelled is what checkout
                    // takes first.
                    .arg(format!("{oid}^{{commit}}")),
            )
            .await?;
        runner
            .output(
                GitCommand::write("add", self.display_path())
                    .arg("add")
                    .literal_paths([path]),
            )
            .await
            .map(|_| ())
    }

    /// Leaves the worktree copy as a checkout would have written it.
    ///
    /// The bytes just staged are the repository's own: no line endings converted, no smudge
    /// filter run over them. Written out as they are they leave an LF file in a
    /// `core.autocrlf` checkout, and under Git LFS a pointer of a few lines where the asset
    /// should be. Neither is ever reported, because cleaning those bytes again gives back
    /// exactly what the index holds, so git calls the worktree clean and the file stays wrong
    /// until something else checks it out.
    ///
    /// The file is removed first because `checkout-index` returns without doing anything when
    /// the index's stat information already matches what is on disk, which it does: `git add`
    /// recorded it a moment ago. `-u` has git record the new stat itself, and without it every
    /// resolved file is reported modified with an empty diff from then on.
    async fn checkout_form(&self, runner: &GitRunner, path: &str) {
        let full = self.display_path().join(path);
        // Taken away rather than overwritten, so a symlink is replaced rather than written
        // through. Already gone is fine: the user may have deleted the conflicted file before
        // choosing a side, and `checkout-index` puts it back either way.
        match std::fs::remove_file(&full) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                tracing::warn!(error = %e, path, "could not replace the resolved file");
                return;
            }
        }
        if let Err(e) = runner
            .output(
                GitCommand::write("checkout-index", self.display_path())
                    .args(["checkout-index", "-u", "-f", "--"])
                    .arg(path),
            )
            .await
        {
            // A smudge filter that fails is git's own business: it warns and writes the blob
            // unconverted. Reaching here means git could not write the file at all, and
            // nothing is there now, so put back what the index holds rather than a hole.
            tracing::warn!(error = %e, path, "git would not write the resolved file back");
            self.write_index_form(runner, path, &full).await;
        }
    }

    async fn write_index_form(&self, runner: &GitRunner, path: &str, full: &std::path::Path) {
        let read = runner
            .output(
                GitCommand::read("cat-file", self.display_path())
                    .args(["cat-file", "blob"])
                    .arg(format!(":0:{path}")),
            )
            .await;
        let put_back = read.and_then(|o| std::fs::write(full, o.stdout).map_err(CoralError::from));
        if let Err(e) = put_back {
            tracing::warn!(error = %e, path, "could not restore the resolved file");
        }
    }

    fn write_worktree(&self, path: &str, content: &BString) -> Result<(), CoralError> {
        let full = self.display_path().join(path);
        if let Some(parent) = full.parent() {
            std::fs::create_dir_all(parent)?;
        }
        // Taken away rather than written over, because the path may be a symlink and writing
        // would go through it into the file it points at.
        match std::fs::remove_file(&full) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        std::fs::write(full, content)?;
        Ok(())
    }
}
