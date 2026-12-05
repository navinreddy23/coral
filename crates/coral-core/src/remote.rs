use bstr::ByteSlice;

use crate::error::CoralError;
use crate::process::{GitCommand, GitRunner, Sink};
use crate::repo::RepoLocation;

/// A configured remote.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "types.ts"))]
#[serde(rename_all = "camelCase")]
pub struct Remote {
    pub name: String,
    pub fetch_url: String,
    /// Where a push goes, in git's order: `fetch_url` alone, unless push URLs are configured,
    /// when it goes to every one of them.
    pub push_urls: Vec<String>,
    /// Whether every push goes to the repository `fetch_url` names: its one URL, rewritten for
    /// pushing or not, or push URLs that are the fetch URL byte for byte.
    pub pushes_where_it_fetches: bool,
}

impl Remote {
    /// Whether git reaches it over ssh, to fetch or to push.
    #[must_use]
    pub fn over_ssh(&self) -> bool {
        over_ssh(&self.fetch_url) || self.push_urls.iter().any(|url| over_ssh(url))
    }
}

/// Whether git would run ssh for `url`: an `ssh://` URL, or the scp-like `[user@]host:path`.
///
/// git's own rule, from `url_is_local_not_ssh` in `connect.c`: a colon with no slash before
/// it is a host, unless it is a Windows drive. A `helper::address` belongs to a remote helper.
#[must_use]
pub fn over_ssh(url: &str) -> bool {
    let url = url.trim();
    if let Some((scheme, _)) = url.split_once("://") {
        return matches!(scheme, "ssh" | "git+ssh" | "ssh+git");
    }
    let Some(colon) = url.find(':') else {
        return false;
    };
    let helper = url[colon..].starts_with("::")
        && url[..colon]
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b));
    let slash_first = url.find('/').is_some_and(|slash| slash < colon);
    let drive = cfg!(windows) && colon == 1 && url.as_bytes()[0].is_ascii_alphabetic();
    !helper && !slash_first && !drive
}

/// How much more of a shallow clone's history to fetch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "types.ts"))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Deepen {
    /// This many more commits behind each shallow boundary.
    By { commits: u32 },
    /// Everything, so the clone is no longer shallow.
    All,
}

/// One phase of a transfer, as git reports it on stderr.
///
/// Not exported to `types.ts`: the window never sees a transfer phase, and this shares a name
/// with the rebase progress that it does see. Two types exporting under one name meant
/// whichever test ran last decided what `Progress` was, and the window's own type was the one
/// that lost.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    /// "Counting objects", "Receiving objects", and so on.
    pub phase: String,
    pub current: u64,
    pub total: u64,
    pub percent: u8,
    /// True when the phase is running on the server rather than locally.
    pub remote: bool,
    /// True for the final line of a phase.
    pub done: bool,
}

/// Parses one `--progress` line.
///
/// Lines look like `Counting objects:  11% (1/9)` and may be prefixed `remote: ` when the
/// server is reporting, suffixed `, done.`, and padded with trailing spaces. Anything that is
/// not a percentage report — "Delta compression using up to 16 threads" — yields `None`.
#[must_use]
pub fn parse_progress(line: &[u8]) -> Option<Progress> {
    let text = line.to_str().ok()?.trim();
    let (remote, text) = match text.strip_prefix("remote: ") {
        Some(rest) => (true, rest.trim()),
        None => (false, text),
    };

    let (phase, rest) = text.split_once(':')?;
    let rest = rest.trim();
    let done = rest.ends_with("done.");

    let percent_end = rest.find('%')?;
    let percent: u8 = rest[..percent_end].trim().parse().ok()?;

    // The counts are the first parenthesised pair after the percentage.
    let open = rest.find('(')?;
    let close = rest[open..].find(')')? + open;
    let (current, total) = rest[open + 1..close].split_once('/')?;

    Some(Progress {
        phase: phase.trim().to_owned(),
        current: current.trim().parse().ok()?,
        total: total.trim().parse().ok()?,
        percent,
        remote,
        done,
    })
}

/// What happened to one ref during a push.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "types.ts"))]
#[serde(rename_all = "snake_case")]
pub enum PushFlag {
    /// Fast-forwarded.
    Ok,
    /// Updated, but not a fast-forward.
    Forced,
    Deleted,
    New,
    Rejected,
    UpToDate,
}

impl PushFlag {
    const fn from_char(c: u8) -> Option<Self> {
        Some(match c {
            b' ' => Self::Ok,
            b'+' => Self::Forced,
            b'-' => Self::Deleted,
            b'*' => Self::New,
            b'!' => Self::Rejected,
            b'=' => Self::UpToDate,
            _ => return None,
        })
    }

    #[must_use]
    pub const fn is_failure(self) -> bool {
        matches!(self, Self::Rejected)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "types.ts"))]
#[serde(rename_all = "camelCase")]
pub struct PushResult {
    pub flag: PushFlag,
    pub local: String,
    pub remote: String,
    /// git's own words, e.g. "[new branch]" or the reason for a rejection.
    pub summary: String,
}

/// Parses `git push --porcelain` output.
///
/// # Errors
/// Never; unrecognised lines are skipped, because git also prints a `To <url>` header and a
/// trailing `Done`.
#[must_use]
pub fn parse_push(stdout: &[u8]) -> Vec<PushResult> {
    stdout
        .split(|b| *b == b'\n')
        .filter_map(|line| {
            let flag = PushFlag::from_char(*line.first()?)?;
            // The flag is one character followed by a tab, so the remainder starts with the
            // separator; splitting without dropping it yields an empty first field.
            let rest = line.get(1..)?.to_str().ok()?.strip_prefix('\t')?;
            let mut fields = rest.splitn(2, '\t');
            let refs = fields.next()?;
            let (local, remote) = refs.split_once(':')?;
            Some(PushResult {
                flag,
                local: local.to_owned(),
                remote: remote.to_owned(),
                summary: fields.next().unwrap_or_default().trim().to_owned(),
            })
        })
        .collect()
}

/// How a pull should integrate the fetched commits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PullMode {
    /// Refuse unless the local branch can fast-forward.
    #[default]
    FfOnly,
    Merge,
    Rebase,
}

/// What to push.
// Independent switches that map one-to-one onto git's own flags; grouping them into enums
// would obscure rather than clarify what is passed through.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Debug, Default)]
pub struct PushOpts {
    pub remote: Option<String>,
    /// Defaults to the current branch.
    pub refspec: Option<String>,
    pub set_upstream: bool,
    /// Overwrite a remote tag, but only if it is where it was read just before the push. A
    /// branch is forced through [`RepoLocation::force_push`], on a lease read beforehand.
    pub force_with_lease: bool,
    pub tags: bool,
    /// Remove the remote branch instead of updating it.
    pub delete: bool,
}

impl PushOpts {
    /// Whether this forces something other than one named tag, which [`RepoLocation::push`]
    /// refuses.
    #[must_use]
    pub fn forces_a_branch(&self) -> bool {
        self.force_with_lease
            && !self
                .refspec
                .as_deref()
                .is_some_and(|r| r.starts_with("refs/tags/"))
    }
}

// One URL of a `remote -v` line and whether a push goes to it: "<url> (fetch)", with a partial
// clone's filter after it as "<url> (fetch) [blob:none]", or nothing at all for a remote with
// only a push URL; "<url> (push)". See `get_one_entry` in git's builtin/remote.c.
fn listed_url(rest: &[u8]) -> (&[u8], bool) {
    let rest = match rest.rfind(" (fetch) [") {
        Some(at) if rest.ends_with(b"]") => &rest[..at + " (fetch)".len()],
        _ => rest,
    };
    match rest.strip_suffix(b" (push)") {
        Some(url) => (url, true),
        None => (rest.strip_suffix(b" (fetch)").unwrap_or(rest), false),
    }
}

// Bytes that are not UTF-8 are shown escaped rather than replaced, where two URLs read as one.
// Compared, URLs are the bytes they are: `\xff` escaped is also a URL spelled that way.
fn shown(url: &[u8]) -> String {
    url.to_str()
        .map_or_else(|_| url.escape_ascii().to_string(), str::to_owned)
}

// A remote as `remote -v` lists it, with the URLs as the bytes they are.
pub(crate) struct Listed {
    pub(crate) remote: Remote,
    pub(crate) fetch: Vec<u8>,
    pub(crate) pushes: Vec<Vec<u8>>,
}

// "<name>\t<url> (fetch)", then a "(push)" line for each URL a push goes to.
fn listed_remotes(stdout: &[u8]) -> Vec<Listed> {
    let mut listed: Vec<Listed> = Vec::new();
    for line in stdout.split(|b| *b == b'\n').filter(|l| !l.is_empty()) {
        let Some((name, rest)) = line.split_once_str("\t") else {
            continue;
        };
        let name = name.to_str_lossy();
        let (url, pushes) = listed_url(rest);
        match listed.iter_mut().find(|l| l.remote.name == name) {
            Some(existing) if pushes => {
                existing.remote.push_urls.push(shown(url));
                existing.pushes.push(url.to_vec());
            }
            Some(_) => {}
            None => listed.push(Listed {
                remote: Remote {
                    name: name.into_owned(),
                    fetch_url: shown(url),
                    push_urls: Vec::new(),
                    pushes_where_it_fetches: false,
                },
                fetch: url.to_vec(),
                pushes: Vec::new(),
            }),
        }
    }
    listed
}

// How many URLs of each kind a remote's configuration gives.
#[derive(Default)]
struct Urls {
    fetch: usize,
    push: usize,
    // A newline, which `remote -v` prints across two lines, the second read as no line at all;
    // or nothing, which git 2.46 reads as clearing the list and earlier gits as a URL, and
    // beside a `.git/remotes` file sends the push to every URL there.
    unreadable: bool,
}

// `git config -z --get-regexp` records, `key\nvalue\0`. A remote's name may hold dots, so it is
// what lies between `remote.` and the last one.
fn configured_urls(stdout: &[u8]) -> std::collections::HashMap<String, Urls> {
    let mut found: std::collections::HashMap<String, Urls> = std::collections::HashMap::new();
    for record in stdout.split(|b| *b == 0).filter(|r| !r.is_empty()) {
        let (key, value) = record.split_once_str("\n").unwrap_or((record, b""));
        let Some((name, kind)) = key
            .strip_prefix(b"remote.")
            .and_then(|rest| rest.rsplit_once_str("."))
        else {
            continue;
        };
        let urls = found.entry(name.to_str_lossy().into_owned()).or_default();
        match kind {
            b"url" => urls.fetch += 1,
            b"pushurl" => urls.push += 1,
            _ => continue,
        }
        urls.unreadable |= value.is_empty() || value.contains(&b'\n');
    }
    found
}

// Its one URL and no push URL is pushed to as written or rewritten by
// `url.<base>.pushInsteadOf`, the user's own word that it is the same repository, as https to
// fetch and ssh to push are. Otherwise every push URL is the fetch URL, as listed after git's
// rewriting, or a push goes somewhere the tracking refs say nothing of.
fn pushes_where_it_fetches(urls: &Urls, fetch: &[u8], pushes: &[Vec<u8>]) -> bool {
    if urls.unreadable || urls.fetch == 0 {
        return false;
    }
    if urls.push == 0 {
        return urls.fetch == 1;
    }
    !pushes.is_empty() && pushes.iter().all(|url| url == fetch)
}

impl RepoLocation {
    /// Lists configured remotes.
    ///
    /// # Errors
    /// Propagates git failures.
    pub async fn remotes(&self, runner: &GitRunner) -> Result<Vec<Remote>, CoralError> {
        Ok(self
            .listed_remotes(runner)
            .await?
            .into_iter()
            .map(|listed| listed.remote)
            .collect())
    }

    // Every remote, with the URLs as the bytes they are beside it.
    pub(crate) async fn listed_remotes(
        &self,
        runner: &GitRunner,
    ) -> Result<Vec<Listed>, CoralError> {
        let out = runner
            .output(GitCommand::read("remote", self.display_path()).args(["remote", "--verbose"]))
            .await?;
        let cmd = GitCommand::read("config", self.display_path()).args([
            "config",
            "-z",
            "--get-regexp",
            r"^remote\..*\.(url|pushurl)$",
        ]);
        let urls = match runner.output(cmd).await {
            Ok(found) => configured_urls(&found.stdout),
            // `git config` exits 1 when nothing matches.
            Err(CoralError::GitExit { code: 1, .. }) => std::collections::HashMap::new(),
            Err(e) => return Err(e),
        };
        Ok(listed_remotes(&out.stdout)
            .into_iter()
            .map(|mut listed| {
                listed.remote.pushes_where_it_fetches =
                    urls.get(&listed.remote.name).is_some_and(|urls| {
                        pushes_where_it_fetches(urls, &listed.fetch, &listed.pushes)
                    });
                listed
            })
            .collect())
    }

    /// Adds a remote.
    ///
    /// # Errors
    /// Propagates git failures, including a name already in use.
    pub async fn remote_add(
        &self,
        runner: &GitRunner,
        name: &str,
        url: &str,
    ) -> Result<(), CoralError> {
        runner
            .output(
                GitCommand::write("remote", self.display_path()).args(["remote", "add", name, url]),
            )
            .await
            .map(|_| ())
    }

    /// Removes a remote and its tracking branches.
    ///
    /// # Errors
    /// Propagates git failures.
    pub async fn remote_remove(&self, runner: &GitRunner, name: &str) -> Result<(), CoralError> {
        runner
            .output(
                GitCommand::write("remote", self.display_path()).args(["remote", "remove", name]),
            )
            .await
            .map(|_| ())
    }

    /// Renames a remote, moving its tracking branches with it.
    ///
    /// # Errors
    /// Propagates git failures.
    pub async fn remote_rename(
        &self,
        runner: &GitRunner,
        from: &str,
        to: &str,
    ) -> Result<(), CoralError> {
        runner
            .output(
                GitCommand::write("remote", self.display_path())
                    .args(["remote", "rename", from, to]),
            )
            .await
            .map(|_| ())
    }

    /// Changes a remote's URL.
    ///
    /// # Errors
    /// Propagates git failures.
    pub async fn remote_set_url(
        &self,
        runner: &GitRunner,
        name: &str,
        url: &str,
    ) -> Result<(), CoralError> {
        runner
            .output(
                GitCommand::write("remote", self.display_path())
                    .args(["remote", "set-url", name, url]),
            )
            .await
            .map(|_| ())
    }

    /// Drops tracking branches whose remote counterparts are gone.
    ///
    /// # Errors
    /// Propagates git failures.
    pub async fn remote_prune(&self, runner: &GitRunner, name: &str) -> Result<(), CoralError> {
        runner
            .output(
                GitCommand::network("remote", self.display_path()).args(["remote", "prune", name]),
            )
            .await
            .map(|_| ())
    }

    /// Fetches from one remote, or from all of them.
    ///
    /// Fetching everything is one `git fetch --all`, not one process per remote: git shares
    /// the object store and the connection setup between them.
    ///
    /// # Errors
    /// Propagates git failures.
    pub async fn fetch<F>(
        &self,
        runner: &GitRunner,
        remote: Option<&str>,
        prune: bool,
        on_progress: F,
    ) -> Result<(), CoralError>
    where
        F: FnMut(Progress),
    {
        let extra: &[&str] = if prune { &["--prune"] } else { &[] };
        self.fetch_with(runner, remote, extra, on_progress).await
    }

    /// Fetches more of the history a shallow clone left out.
    ///
    /// Moves no ref: what changes is `shallow`, the list of commits whose parents were not
    /// fetched, and the commits behind them. Only the branches the clone already fetches get
    /// deeper; a single-branch clone stays single-branch, which was a choice made at cloning.
    ///
    /// With no remote named, from `origin`, or the first remote when there is none of that
    /// name. Not `--all`: once there are two remotes, git passes neither `--deepen` nor
    /// `--unshallow` on to the fetches it starts, and they succeed having fetched nothing.
    ///
    /// # Errors
    /// Propagates git failures, including asking a clone that is not shallow to unshallow.
    pub async fn deepen<F>(
        &self,
        runner: &GitRunner,
        remote: Option<&str>,
        how: Deepen,
        on_progress: F,
    ) -> Result<(), CoralError>
    where
        F: FnMut(Progress),
    {
        let flag = match how {
            Deepen::By { commits } => format!("--deepen={commits}"),
            Deepen::All => "--unshallow".to_owned(),
        };
        let remote = if let Some(named) = remote {
            Some(named.to_owned())
        } else {
            let remotes = self.remotes(runner).await?;
            remotes
                .iter()
                .find(|r| r.name == "origin")
                .or_else(|| remotes.first())
                .map(|r| r.name.clone())
        };
        self.fetch_with(runner, remote.as_deref(), &[flag.as_str()], on_progress)
            .await
    }

    async fn fetch_with<F>(
        &self,
        runner: &GitRunner,
        remote: Option<&str>,
        extra: &[&str],
        mut on_progress: F,
    ) -> Result<(), CoralError>
    where
        F: FnMut(Progress),
    {
        let mut cmd = GitCommand::network("fetch", self.display_path())
            .args(["fetch", "--progress"])
            .args(extra);
        cmd = match remote {
            Some(name) => cmd.arg("--end-of-options").arg(name),
            None => cmd.arg("--all"),
        };

        // Progress is written to stderr with carriage returns, so it is read as records
        // delimited by CR rather than by newline.
        runner
            .stream_err(cmd, |line| {
                if let Some(p) = parse_progress(line) {
                    on_progress(p);
                }
                Ok(Sink::Continue)
            })
            .await
    }

    /// The `--force-with-lease` argument, with an expectation where git cannot supply one.
    ///
    /// Bare, the lease is compared against the remote-tracking ref. A tag has none — nothing
    /// keeps `refs/remotes/origin/tags/*` — so every forced tag push was refused with "stale
    /// info", and a tag that had been moved could not be published from the window at all.
    ///
    /// For a tag the value the remote holds is read and named, which is what the lease then
    /// stands on: it still refuses if the tag moves between that read and the push. An empty
    /// expectation is git's way of saying the ref must not exist, which is the honest lease
    /// when the remote has no such tag.
    ///
    /// # Errors
    /// Propagates git failures from reading the remote.
    async fn lease_arg(&self, runner: &GitRunner, opts: &PushOpts) -> Result<String, CoralError> {
        let (Some(remote), Some(refspec)) = (opts.remote.as_deref(), opts.refspec.as_deref())
        else {
            return Ok("--force-with-lease".to_owned());
        };
        let Some(tag) = refspec.strip_prefix("refs/tags/") else {
            return Ok("--force-with-lease".to_owned());
        };
        let held = self
            .remote_tag(runner, remote, tag)
            .await?
            .unwrap_or_default();
        Ok(format!("--force-with-lease=refs/tags/{tag}:{held}"))
    }

    /// What `remote` holds under `refs/tags/{tag}`, or `None` when it has no such tag.
    ///
    /// Asked of the remote itself: git keeps no record of which tags a remote has, so nothing
    /// local can say whether a tag was ever pushed there.
    ///
    /// # Errors
    /// Propagates git failures, including an unreachable remote.
    pub async fn remote_tag(
        &self,
        runner: &GitRunner,
        remote: &str,
        tag: &str,
    ) -> Result<Option<String>, CoralError> {
        let out = runner
            .output(
                GitCommand::network("ls-remote", self.display_path())
                    .args(["ls-remote", "--tags", "--end-of-options", remote])
                    .arg(format!("refs/tags/{tag}")),
            )
            .await?;
        // Two lines for an annotated tag: the tag object, then the commit it peels to under
        // `^{}`. The ref points at the first.
        Ok(String::from_utf8_lossy(&out.stdout)
            .lines()
            .find(|line| line.ends_with(&format!("refs/tags/{tag}")))
            .and_then(|line| line.split_whitespace().next())
            .map(str::to_owned))
    }

    /// Pushes to a remote.
    ///
    /// Forcing always uses `--force-with-lease`, never a bare `--force`: the lease refuses when
    /// the remote ref has moved since we last saw it, which is the case where a plain force
    /// silently destroys someone else's work.
    ///
    /// # Errors
    /// [`CoralError::Refused`] for a forced push of anything but a named tag. Propagates git
    /// failures. A rejected ref is reported in the results rather than as an error, so the
    /// caller can show which refs failed and why.
    pub async fn push<F>(
        &self,
        runner: &GitRunner,
        opts: &PushOpts,
        on_progress: F,
    ) -> Result<Vec<PushResult>, CoralError>
    where
        F: FnMut(Progress),
    {
        // A bare lease stands on wherever the remote-tracking ref is when the push runs, and
        // any fetch moves that; a `+` in `remote.<name>.push` lifts it altogether, and a name
        // alone is mapped to another branch under `push.default=upstream`.
        if opts.forces_a_branch() {
            return Err(CoralError::Refused {
                label: "force push",
                detail: "a branch is forced only on a lease read beforehand, through a force \
                         push of its own"
                    .to_owned(),
            });
        }
        // A `+` forces with no lease at all, over commits never seen here.
        if opts.refspec.as_deref().is_some_and(|r| r.starts_with('+')) {
            return Err(CoralError::Refused {
                label: "force push",
                detail: "a `+` forces with no lease; force with --force-with-lease instead"
                    .to_owned(),
            });
        }
        let mut cmd = GitCommand::network("push", self.display_path()).args([
            "push",
            "--porcelain",
            "--progress",
        ]);
        if opts.set_upstream {
            cmd = cmd.arg("--set-upstream");
        }
        if opts.force_with_lease {
            cmd = cmd.arg(self.lease_arg(runner, opts).await?);
        }
        if opts.tags {
            cmd = cmd.arg("--tags");
        }
        if opts.delete {
            cmd = cmd.arg("--delete");
        }
        // `--set-upstream` alone is not enough: with no upstream configured git does not know
        // which remote to set, and answers "the current branch has no upstream branch" — which
        // is the case the flag exists for. Naming the remote and the branch is what
        // `git push --set-upstream origin main` does, and what this has to do for itself.
        let chosen = match (&opts.remote, &opts.refspec) {
            (None, None) if opts.set_upstream => self.first_push_target(runner).await?,
            _ => None,
        };
        // What follows is named by the user, and one spelled like an option was read as one:
        // `coral push origin -- --force` replaced a teammate's commit with no lease.
        cmd = cmd.arg("--end-of-options");
        if let Some(remote) = opts
            .remote
            .as_deref()
            .or(chosen.as_ref().map(|c| c.0.as_str()))
        {
            cmd = cmd.arg(remote);
        }
        // Named in full, still at one end so git maps it as it would the branch: short, a
        // branch with a tag's name matched both and was refused.
        let branch = chosen.map(|(_, branch)| format!("refs/heads/{branch}"));
        if let Some(refspec) = opts.refspec.as_deref().or(branch.as_deref()) {
            cmd = cmd.arg(refspec);
        }
        self.send_push(runner, cmd, on_progress).await
    }

    /// Where git's own push would send each ref, as `git push --dry-run` answers; nothing is
    /// sent.
    ///
    /// # Errors
    /// Propagates git failures that no rejected ref explains, such as a push that goes nowhere.
    pub async fn push_goes(
        &self,
        runner: &GitRunner,
        remote: Option<&str>,
        refspec: Option<&str>,
    ) -> Result<Vec<PushResult>, CoralError> {
        let cmd = GitCommand::network("push", self.display_path())
            .args(["push", "--dry-run", "--porcelain", "--end-of-options"])
            .args(remote)
            .args(refspec);
        self.send_push(runner, cmd, |_| {}).await
    }

    /// Runs a `git push --porcelain`, reporting progress, and reads its per-ref answers.
    ///
    /// # Errors
    /// Propagates git failures that no rejected ref explains.
    pub(crate) async fn send_push<F>(
        &self,
        runner: &GitRunner,
        cmd: GitCommand,
        mut on_progress: F,
    ) -> Result<Vec<PushResult>, CoralError>
    where
        F: FnMut(Progress),
    {
        let mut stdout = Vec::new();
        let outcome = runner
            .stream_both(
                cmd,
                |line| {
                    stdout.extend_from_slice(line);
                    stdout.push(b'\n');
                    Ok(Sink::Continue)
                },
                |line| {
                    if let Some(p) = parse_progress(line) {
                        on_progress(p);
                    }
                    Ok(Sink::Continue)
                },
            )
            .await;

        let results = parse_push(&stdout);
        match outcome {
            Ok(()) => Ok(results),
            // A rejection is reported per-ref; only report an error if nothing explains it.
            Err(e) if results.iter().any(|r| r.flag.is_failure()) => {
                let _ = e;
                Ok(results)
            }
            Err(e) => Err(e),
        }
    }

    /// Where a branch with no upstream should be pushed the first time.
    ///
    /// `origin` when there is one, since that is what a clone makes and what everything else
    /// assumes; otherwise the only remote, because with exactly one there is no choice to make.
    /// `None` when the repository has no remotes or several and none called `origin` — git's own
    /// error is clearer than a guess would be.
    pub(crate) async fn first_push_target(
        &self,
        runner: &GitRunner,
    ) -> Result<Option<(String, String)>, CoralError> {
        let crate::repo::Head::Branch { name } = self.head(runner).await? else {
            // A detached HEAD has no branch to set an upstream for.
            return Ok(None);
        };

        let remotes = self.remotes(runner).await?;
        let picked = remotes.iter().find(|r| r.name == "origin").or_else(|| {
            if remotes.len() == 1 {
                remotes.first()
            } else {
                None
            }
        });
        Ok(picked.map(|r| (r.name.clone(), name)))
    }

    /// Fetches and integrates, in the way the caller asked for, stashing uncommitted work
    /// around it when `autostash` is set.
    ///
    /// # Errors
    /// [`CoralError::Refused`] for a remote spelled like an option; otherwise propagates git
    /// failures, and a stopped merge or rebase is reported as an outcome.
    pub async fn pull<F>(
        &self,
        runner: &GitRunner,
        remote: Option<&str>,
        mode: PullMode,
        autostash: bool,
        on_progress: F,
    ) -> Result<crate::ops::OpOutcome, CoralError>
    where
        F: FnMut(&Progress),
    {
        // Refused rather than put after `--end-of-options`: git's pull hands the remote on to
        // fetch without one of its own, and `--upload-pack=<command>` still ran the command.
        if let Some(name) = remote.filter(|r| r.starts_with('-')) {
            return Err(CoralError::Refused {
                label: "pull",
                detail: format!("{name} is not a remote: git would read it as an option"),
            });
        }
        let mut cmd = GitCommand::network("pull", self.display_path()).args([
            "pull",
            "--progress",
            "--no-edit",
        ]);
        cmd = match mode {
            PullMode::FfOnly => cmd.arg("--ff-only"),
            PullMode::Merge => cmd.arg("--no-rebase"),
            PullMode::Rebase => cmd.arg("--rebase"),
        };
        if autostash {
            // Stashes uncommitted work before and applies it after (see `git help pull`). An
            // apply that conflicts keeps the entry, so nothing is lost either way.
            cmd = cmd.arg("--autostash");
        }
        if let Some(name) = remote {
            cmd = cmd.arg(name);
            // And the branch, whenever there is one. `git pull <remote>` asks git to work out
            // which branch to integrate, and it works that out from the current branch's
            // upstream — so naming a remote that is not the upstream's answers "there is no
            // tracking information for the current branch" and pulls nothing. That is every
            // pull from a second remote, which is the only reason to name one at all.
            // An unborn branch counts. `git pull origin main` into a fresh repository is how
            // one is seeded, and it is the case with no upstream by definition. Named in full:
            // git reads a short name as a tag first, and a branch `v1.0` pulled the release
            // tag (the order is in gitrevisions(7), `<refname>`).
            match self.head(runner).await? {
                crate::repo::Head::Branch { name: branch }
                | crate::repo::Head::Unborn { name: branch } => {
                    cmd = cmd.arg(format!("refs/heads/{branch}"));
                }
                // Nothing to integrate into, and git says so better than a guess would.
                crate::repo::Head::Detached { .. } => {}
            }
        }

        self.run_stoppable_watching(runner, cmd, on_progress).await
    }
}

#[cfg(test)]
mod tests {
    use super::over_ssh;

    #[test]
    fn ssh_urls_and_scp_like_addresses_are_ssh() {
        for url in [
            "ssh://git@example.org/team/project.git",
            "ssh://git@example.org:2222/team/project.git",
            "git+ssh://example.org/project.git",
            "git@gitlab.com:open-source-23/coral.git",
            "example.org:project.git",
            "[git@example.org:2222]:project.git",
            "  git@github.com:me/thing.git  ",
        ] {
            assert!(over_ssh(url), "{url}");
        }
    }

    #[test]
    fn everything_else_is_not() {
        for url in [
            "https://github.com/torvalds/linux.git",
            "http://example.org/x.git",
            "git://example.org/x.git",
            "file:///srv/git/x.git",
            "/srv/git/x.git",
            "../sibling.git",
            "./with:colon/after/slash",
            "persistent-https::https://example.org/x.git",
            "",
        ] {
            assert!(!over_ssh(url), "{url}");
        }
    }
}
