//! A forced push of one branch, and what it would replace, read once so the force stands on
//! exactly what was read.
//!
//! A bare `--force-with-lease` compares the remote with the remote-tracking ref as it is when
//! the push runs, and anything that fetches in the meantime moves that ref: the timer, the
//! terminal beside the graph, an editor. A question left open for a minute was enough for a
//! teammate's commit to arrive, be fetched, and be forced away. Pinning the lease to the value
//! the question was asked about makes a fetch harmless: the push is then refused as stale.
//! See docs/DECISIONS.md, "A forced push stands on what was read".

use crate::blame::is_whole_id;
use crate::config::{AppConfig, Scope, truthy};
use crate::error::CoralError;
use crate::process::{GitCommand, GitRunner};
use crate::remote::{Progress, PushResult};
use crate::repo::RepoLocation;

// The most commits a force may be judged to replace. Beyond this it is not judged at all,
// so a branch reset onto something unrelated does not walk a whole history to say so.
const JUDGED: u32 = 1000;

// The longest reflog read whole, and how many of its entries are named to git at once.
const LOGGED: usize = 2000;
const NAMED_AT_ONCE: usize = 200;

/// Where a forced push goes and what it stands on.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "types.ts"))]
#[serde(rename_all = "camelCase")]
pub struct Lease {
    pub remote: String,
    /// The branch, short name: the same on both sides.
    pub branch: String,
    /// What the remote must still hold for the push to go through: the remote-tracking ref as
    /// it was read. `None` when there is none, which is the lease that the remote has no such
    /// branch.
    pub expect: Option<String>,
    /// What is pushed: the branch as it was read, not as it is when the push runs.
    pub tip: String,
    /// Where the remote fetched from and then where it pushed to, as git rewrites them, when
    /// the plan was read: the force goes nowhere else.
    pub urls: Vec<String>,
}

/// Whose commits a force would take off the remote.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "types.ts"))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Replaces {
    /// Only commits this clone pushed itself, under this identity, all since replaced here: a
    /// branch rebased, amended or reset after it was pushed.
    OwnOnly { commits: u32 },
    /// The remote had nothing this branch does not, as it was last read here.
    Nothing,
    /// Not shown to be only those. Says nothing either way.
    Unproven,
}

/// A forced push read and judged, for the window to ask about.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "types.ts"))]
#[serde(rename_all = "camelCase")]
pub struct ForcePlan {
    pub lease: Lease,
    pub replaces: Replaces,
}

// One entry of a remote-tracking ref's reflog: the value it took, and why.
struct Logged {
    oid: String,
    by_push: bool,
}

// A remote-tracking ref's reflog, newest first, and what the ref held before its oldest entry.
struct Reflog {
    entries: Vec<Logged>,
    // `None` when the oldest entry made the ref. A clone writes its remote-tracking refs with
    // no entry at all, and an expiry takes the oldest entries first.
    before: Option<String>,
}

impl RepoLocation {
    /// Reads a forced push of `branch` to `remote` and judges what it would replace.
    ///
    /// With neither named, the branch checked out and the remote a push of it goes to, chosen
    /// as [`push`](Self::push) chooses. A branch alone is not planned: git would pick its remote
    /// from configuration Coral does not read, and the plan must be the push.
    ///
    /// # Errors
    /// Propagates git failures.
    pub async fn force_plan(
        &self,
        runner: &GitRunner,
        remote: Option<&str>,
        branch: Option<&str>,
    ) -> Result<Option<ForcePlan>, CoralError> {
        let Some((remote, branch)) = self.force_target(runner, remote, branch).await? else {
            return Ok(None);
        };
        let Some(urls) = self.where_it_lands(runner, &remote, &branch).await? else {
            return Ok(None);
        };
        let Some(tip) = self
            .resolved(runner, &format!("refs/heads/{branch}"))
            .await?
        else {
            return Ok(None);
        };
        let tracking = tracking(&remote, &branch);
        let expect = self.resolved(runner, &tracking).await?;
        let replaces = match &expect {
            Some(x) => self.replaces(runner, &tracking, x, &tip).await?,
            None => Replaces::Unproven,
        };
        Ok(Some(ForcePlan {
            lease: Lease {
                remote,
                branch,
                expect,
                tip,
                urls,
            },
            replaces,
        }))
    }

    // With no names, the push is the toolbar's, and its branch has no refusal line to say
    // where it went: only a branch git's own push sends to the same name on that remote is
    // planned. A mapping to `me/*`, or a branch following another name, had the force replace
    // a teammate's branch of this one's name.
    //
    // `@{push}` is where the push goes as the remote's fetch maps it back, not the place
    // itself: pushed to `alice/*` and fetched from there into `origin/*`, a branch read as
    // pushed to its own name. Under a remote's own push mapping nothing here can say where a
    // branch lands short of asking the remote, so none is planned; without one, `push.default`
    // decides and `@{push}` follows it.
    async fn force_target(
        &self,
        runner: &GitRunner,
        remote: Option<&str>,
        branch: Option<&str>,
    ) -> Result<Option<(String, String)>, CoralError> {
        let branch = branch.map(|b| b.strip_prefix("refs/heads/").unwrap_or(b));
        Ok(match (remote, branch) {
            (Some(r), Some(b)) => Some((r.to_owned(), b.to_owned())),
            (Some(r), None) => match self.head(runner).await? {
                crate::repo::Head::Branch { name } => Some((r.to_owned(), name)),
                _ => None,
            },
            (None, Some(_)) => None,
            (None, None) => match self.first_push_target(runner).await? {
                Some((r, b))
                    if !self.maps_pushes(runner, &r).await?
                        && self.follows_one(runner, &b).await?
                        && self.pushes_to(runner, &b).await?
                            == Some((r.clone(), tracking(&r, &b))) =>
                {
                    Some((r, b))
                }
                _ => None,
            },
        })
    }

    // The lease expects of the remote's branch what its tracking ref holds, which is the
    // branch's only when the fetch files it there and nothing else files anything there: a
    // clone fetching `alice/*` into `origin/*` holds `alice/feature` as `origin/feature`, and
    // the force went to the shared `feature`, its lease read from another branch. Another
    // remote's fetch counts as much as the remote's own: a fork's filing into `origin/*`, under
    // `push.default=upstream`, had `@{push}` read `origin/feature` for a branch following the
    // fork, a push git's own refuses.
    async fn fetches_as_its_own(
        &self,
        runner: &GitRunner,
        remote: &str,
        branch: &str,
    ) -> Result<bool, CoralError> {
        if self.remotes_in_files() {
            return Ok(false);
        }
        let out = runner
            .output_allowing(
                GitCommand::read("config", self.display_path()).args([
                    "config",
                    "-z",
                    "--get-regexp",
                    r"^remote\..*\.fetch$",
                ]),
                &[1],
            )
            .await?;
        let listed = String::from_utf8_lossy(&out.stdout);
        let own = format!("remote.{remote}.fetch");
        let source = format!("refs/heads/{branch}");
        let mut files_it = false;
        for (key, spec) in listed
            .split('\0')
            .filter_map(|entry| entry.split_once('\n'))
        {
            if files_outside_refs(spec) {
                return Ok(false);
            }
            match fetched_from(spec, &tracking(remote, branch)) {
                Some(from) if key == own && from == source => files_it = true,
                Some(_) => return Ok(false),
                None => {}
            }
        }
        Ok(files_it)
    }

    // A remote can also be a file of its own in `.git/remotes` or `.git/branches`, which git
    // reads where the configuration gives it no URL and which no `config` lists: a fork defined
    // there, filing into `origin/*`, went unseen. See git-fetch(1), REMOTES.
    fn remotes_in_files(&self) -> bool {
        ["remotes", "branches"].iter().any(|dir| {
            std::fs::read_dir(self.common_dir.join(dir))
                .is_ok_and(|mut entries| entries.next().is_some())
        })
    }

    // git's own push of a branch following two upstreams refuses, "multiple upstream branches,
    // refusing to push", while `@{push}` still names the first. See `setup_push_upstream` in
    // git's builtin/push.c.
    async fn follows_one(&self, runner: &GitRunner, branch: &str) -> Result<bool, CoralError> {
        let out = runner
            .output_allowing(
                GitCommand::read("config", self.display_path())
                    .args(["config", "-z", "--get-all"])
                    .arg(format!("branch.{branch}.merge")),
                &[1],
            )
            .await?;
        // Each value ends in a NUL, so one ahead of the last ends a second value. An empty one
        // is an upstream as git counts them, and its own push refused the branch it followed
        // beside another.
        Ok(!out
            .stdout
            .split_last()
            .is_some_and(|(_, ahead)| ahead.contains(&0)))
    }

    async fn maps_pushes(&self, runner: &GitRunner, remote: &str) -> Result<bool, CoralError> {
        let key = format!("remote.{remote}.push");
        Ok(self
            .config_get(runner, Scope::Effective(AppConfig::default()), &key)
            .await?
            .is_some())
    }

    // Where git's own push of `branch` goes: the remote, after `pushRemote` and
    // `remote.pushDefault`, and the remote-tracking ref of the branch there, after
    // `push.default` and `remote.<name>.push`. Both, because a remote's fetch can write under
    // another's name. See gitrevisions(7), @{push}.
    async fn pushes_to(
        &self,
        runner: &GitRunner,
        branch: &str,
    ) -> Result<Option<(String, String)>, CoralError> {
        let out = runner
            .output_allowing(
                GitCommand::read("rev-parse", self.display_path())
                    .args(["rev-parse", "--verify", "--quiet", "--symbolic-full-name"])
                    .arg("--end-of-options")
                    .arg(format!("{branch}@{{push}}")),
                &[1, 128],
            )
            .await?;
        let name = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        if name.is_empty() {
            return Ok(None);
        }
        // A pattern to for-each-ref, which also matches as a glob: the exact name is picked out.
        let local = format!("refs/heads/{branch}");
        let refs = runner
            .output(
                GitCommand::read("for-each-ref", self.display_path())
                    .args(["for-each-ref", "--format=%(refname)%00%(push:remotename)"])
                    .arg(&local),
            )
            .await?;
        let remote = String::from_utf8_lossy(&refs.stdout)
            .lines()
            .find_map(|line| {
                let (refname, remote) = line.split_once('\0')?;
                (refname == local).then(|| remote.to_owned())
            })
            .filter(|remote| !remote.is_empty());
        Ok(remote.map(|remote| (remote, name)))
    }

    /// Pushes `lease.tip` over `lease.branch` on `lease.remote`, only while the remote still
    /// holds `lease.expect` and the branch here is still `lease.tip`.
    ///
    /// The destination is spelled out, `<tip>:refs/heads/<branch>`, and without a `+`. A name
    /// alone is mapped by git: through `remote.<name>.push`, whose `+` overrides any lease, and
    /// under `push.default=upstream` to whatever the branch follows, which forced one branch
    /// over another.
    ///
    /// # Errors
    /// [`CoralError::Refused`] when the branch has moved here since the lease was read; git
    /// failures otherwise. A lease the remote no longer meets is a rejected ref in the results.
    pub async fn force_push<F>(
        &self,
        runner: &GitRunner,
        lease: &Lease,
        on_progress: F,
    ) -> Result<Vec<PushResult>, CoralError>
    where
        F: FnMut(Progress),
    {
        self.still_stands(runner, lease).await?;
        let local = format!("refs/heads/{}", lease.branch);
        // `^{commit}`: git reads a source as a ref name first, and a branch can be named with
        // forty hex digits.
        let source = format!("{}^{{commit}}", lease.tip);
        let cmd = GitCommand::network("push", self.display_path())
            .args(["push", "--porcelain", "--progress"])
            .arg(format!(
                "--force-with-lease={local}:{}",
                lease.expect.as_deref().unwrap_or_default()
            ))
            .arg("--end-of-options")
            .arg(&lease.remote)
            .arg(format!("{source}:{local}"));
        let results = self.send_push(runner, cmd, on_progress).await?;
        // git reports the source as it was given, which names no branch.
        Ok(results
            .into_iter()
            .map(|mut result| {
                if result.local == source {
                    result.local.clone_from(&local);
                }
                result
            })
            .collect())
    }

    // Where the force lands, when the tracking ref is a reading of it: the fetch URL and then
    // the push URLs, after git's rewrites. A push URL of its own, a fork's say, is a place the
    // tracking ref says nothing of: its lease was read from the fetch URL, and so was what it
    // would replace. git pushes to every push URL there is, so one among several is enough.
    async fn where_it_lands(
        &self,
        runner: &GitRunner,
        remote: &str,
        branch: &str,
    ) -> Result<Option<Vec<String>>, CoralError> {
        let Some(found) = self
            .listed_remotes(runner)
            .await?
            .into_iter()
            .find(|r| r.remote.name == remote && r.remote.pushes_where_it_fetches)
        else {
            return Ok(None);
        };
        if !self.fetches_as_its_own(runner, remote, branch).await? {
            return Ok(None);
        }
        Ok(Some(
            std::iter::once(&found.fetch)
                .chain(&found.pushes)
                .map(|url| exact(url))
                .collect(),
        ))
    }

    async fn still_stands(&self, runner: &GitRunner, lease: &Lease) -> Result<(), CoralError> {
        let refused = |detail: String| {
            Err(CoralError::Refused {
                label: "force push",
                detail,
            })
        };
        // A name would be resolved when the push runs: the bare lease again.
        if !std::iter::once(&lease.tip)
            .chain(&lease.expect)
            .all(|id| is_whole_id(id))
        {
            return refused("a force stands on the commits Coral read, not on names".to_owned());
        }
        if !self
            .remotes(runner)
            .await?
            .iter()
            .any(|r| r.name == lease.remote)
        {
            return refused(format!(
                "{} is no longer a remote of this repository, so there is nothing to force",
                lease.remote
            ));
        }
        // Read again: a push URL added in a terminal while the question was open, or the
        // remote pointed at a fork, took the force to a place the lease read nothing of.
        if self
            .where_it_lands(runner, &lease.remote, &lease.branch)
            .await?
            .as_ref()
            != Some(&lease.urls)
        {
            return refused(format!(
                "where {} pushes, or what it fetches into {}, has changed since Coral read it, so \
                 the force would land where nothing was read. Push again to see where it stands.",
                lease.remote,
                tracking(&lease.remote, &lease.branch)
            ));
        }
        // git pushes every ref to a mirror at once and stops on any one named.
        let mirror = format!("remote.{}.mirror", lease.remote);
        if self
            .config_get(runner, Scope::Effective(AppConfig::default()), &mirror)
            .await?
            .is_some_and(|value| truthy(&value))
        {
            return refused(format!(
                "{} is a mirror, which git pushes whole: one branch is not forced to it",
                lease.remote
            ));
        }
        let local = format!("refs/heads/{}", lease.branch);
        if self.resolved(runner, &local).await?.as_deref() != Some(lease.tip.as_str()) {
            return refused(format!(
                "{} has moved since Coral read it for this force, so what it would replace is \
                 no longer what was asked about. Push again to see where it stands.",
                lease.branch
            ));
        }
        Ok(())
    }

    // Whether everything a force would take off the remote is this clone's own, pushed from
    // here and replaced since: four checks, each catching what the others cannot.
    async fn replaces(
        &self,
        runner: &GitRunner,
        tracking: &str,
        expect: &str,
        tip: &str,
    ) -> Result<Replaces, CoralError> {
        // A shallow history cannot say what is reachable from what.
        if self
            .rev_parse_text(runner, "--is-shallow-repository")
            .await?
            == "true"
        {
            return Ok(Replaces::Unproven);
        }
        // Without --cherry-pick: patch ids ignore whitespace, so a teammate's indentation fix
        // would count as the same change as one made here and drop out of what is replaced.
        let removed = vec![expect.to_owned(), format!("^{tip}")];
        let count = self.counted(runner, &removed).await?;
        if count == 0 {
            return Ok(Replaces::Nothing);
        }
        if count > JUDGED {
            return Ok(Replaces::Unproven);
        }
        let Some(log) = self.tracking_reflog(runner, tracking).await? else {
            return Ok(Replaces::Unproven);
        };
        let proven = self.all_by_this_identity(runner, expect, tip).await?
            && self
                .pushed_from_here_only(runner, &log, expect, &removed, count)
                .await?;
        Ok(if proven {
            Replaces::OwnOnly { commits: count }
        } else {
            Replaces::Unproven
        })
    }

    // Every commit replaced was written and committed by the identity this repository
    // commits as. The one check a pruned or expired reflog cannot fool.
    async fn all_by_this_identity(
        &self,
        runner: &GitRunner,
        expect: &str,
        tip: &str,
    ) -> Result<bool, CoralError> {
        let Some(me) = self
            .config_get(runner, Scope::Effective(AppConfig::default()), "user.email")
            .await?
            .filter(|e| !e.trim().is_empty())
        else {
            return Ok(false);
        };
        let out = runner
            .output(
                GitCommand::read("log", self.display_path())
                    // A signature shown is a line of its own, which no email matches.
                    .args(["log", "--no-show-signature", "--format=%ae%x00%ce", expect])
                    .arg(format!("^{tip}")),
            )
            .await?;
        Ok(String::from_utf8_lossy(&out.stdout).lines().all(|line| {
            line.split('\0')
                .all(|email| email.trim().eq_ignore_ascii_case(me.trim()))
        }))
    }

    // The remote-tracking ref last took `expect`, and every commit replaced was reachable
    // from a value it took by being pushed from here, and from no value it took any other
    // way: a fetch, a pull, the clone, a rename, or one older than its reflog.
    async fn pushed_from_here_only(
        &self,
        runner: &GitRunner,
        log: &Reflog,
        expect: &str,
        removed: &[String],
        count: u32,
    ) -> Result<bool, CoralError> {
        if log.entries.first().map(|l| l.oid.as_str()) != Some(expect) {
            return Ok(false);
        }
        let not = |by_push: bool| {
            log.entries
                .iter()
                .filter(|l| l.by_push == by_push)
                .map(|l| format!("^{}", l.oid))
                .collect::<Vec<_>>()
        };
        let pushed = not(true);
        let mut fetched = not(false);
        // What the ref held before its oldest entry came some way the reflog no longer says:
        // the clone, or a fetch since expired.
        fetched.extend(log.before.iter().map(|b| format!("^{b}")));
        let beyond_pushes = self.counted(runner, &[removed, &pushed].concat()).await?;
        if beyond_pushes != 0 {
            return Ok(false);
        }
        Ok(fetched.is_empty()
            || self.counted(runner, &[removed, &fetched].concat()).await? == count)
    }

    // `None` when there is no reflog, or it cannot be read whole. `<ref>@{N}` is the value
    // before the oldest of N entries, which git refuses to name when the oldest entry made the
    // ref.
    async fn tracking_reflog(
        &self,
        runner: &GitRunner,
        tracking: &str,
    ) -> Result<Option<Reflog>, CoralError> {
        let entries = self.reflog_entries(runner, tracking).await?;
        if entries.is_empty()
            || entries.len() > LOGGED
            || !self.unbroken(runner, tracking, &entries).await?
        {
            return Ok(None);
        }
        let before = self
            .resolved(runner, &format!("{tracking}@{{{}}}", entries.len()))
            .await?;
        Ok(Some(Reflog { entries, before }))
    }

    // Every entry is where git itself puts it, and none starts anywhere but where the one
    // before it ended. `log -g` skips an entry whose commit is gone, and a background gc can
    // expire entries between the reads. An expiry of unreachable entries takes them from the
    // middle after a forced update, and with them the fetch that brought a commit in; git
    // checks only the step into the entry it is asked for, so every one is asked for.
    async fn unbroken(
        &self,
        runner: &GitRunner,
        tracking: &str,
        entries: &[Logged],
    ) -> Result<bool, CoralError> {
        for (chunk, logged) in entries.chunks(NAMED_AT_ONCE).enumerate() {
            let first = chunk * NAMED_AT_ONCE;
            let out = runner
                .output_allowing(
                    // No `--end-of-options`: without `--verify` it is echoed as a line of the
                    // output, and every name here starts with `refs/remotes/`.
                    GitCommand::read("rev-parse", self.display_path())
                        .arg("rev-parse")
                        .args((first..first + logged.len()).map(|k| format!("{tracking}@{{{k}}}"))),
                    &[128],
                )
                .await?;
            let stdout = String::from_utf8_lossy(&out.stdout);
            let read: Vec<&str> = stdout.lines().collect();
            if String::from_utf8_lossy(&out.stderr).contains("has gap after")
                || read.len() != logged.len()
                || read
                    .iter()
                    .zip(logged)
                    .any(|(oid, entry)| *oid != entry.oid)
            {
                return Ok(false);
            }
        }
        Ok(true)
    }

    async fn reflog_entries(
        &self,
        runner: &GitRunner,
        tracking: &str,
    ) -> Result<Vec<Logged>, CoralError> {
        let out = runner
            .output_allowing(
                GitCommand::read("log", self.display_path())
                    .args(["log", "--no-show-signature", "--walk-reflogs"])
                    .arg("--format=%H%x00%gs")
                    .arg(tracking)
                    .arg("--"),
                &[128],
            )
            .await?;
        Ok(String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|line| {
                let (oid, said) = line.split_once('\0')?;
                Some(Logged {
                    oid: oid.to_owned(),
                    by_push: said == "update by push",
                })
            })
            .collect())
    }

    // `git rev-list --count` over `args`, read from stdin so a long reflog fits.
    async fn counted(&self, runner: &GitRunner, args: &[String]) -> Result<u32, CoralError> {
        let out = runner
            .output(
                GitCommand::read("rev-list", self.display_path())
                    .args(["rev-list", "--count", "--stdin"])
                    .stdin_bytes(args.join("\n").into_bytes()),
            )
            .await?;
        Ok(String::from_utf8_lossy(&out.stdout)
            .trim()
            .parse()
            .unwrap_or(u32::MAX))
    }

    // What `name` names, or `None` when it names nothing.
    async fn resolved(&self, runner: &GitRunner, name: &str) -> Result<Option<String>, CoralError> {
        let out = runner
            .output_allowing(
                GitCommand::read("rev-parse", self.display_path())
                    .args(["rev-parse", "--verify", "--quiet", "--end-of-options"])
                    .arg(name),
                &[1, 128],
            )
            .await?;
        let oid = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        Ok((!oid.is_empty()).then_some(oid))
    }

    async fn rev_parse_text(&self, runner: &GitRunner, flag: &str) -> Result<String, CoralError> {
        let out = runner
            .output(GitCommand::read("rev-parse", self.display_path()).args(["rev-parse", flag]))
            .await?;
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
    }
}

// What a fetch refspec files as `local`, read backwards: `+refs/heads/*:refs/remotes/o/*`
// fills `refs/remotes/o/x` from `refs/heads/x`. A negative refspec fills nothing.
fn fetched_from(spec: &str, local: &str) -> Option<String> {
    let spec = spec.strip_prefix('+').unwrap_or(spec);
    let (from, to) = spec.split_once(':')?;
    if from.starts_with('^') {
        return None;
    }
    match to.split_once('*') {
        None => (local_ref(to).as_deref() == Some(local)).then(|| from.to_owned()),
        Some((before, after)) => {
            let matched = local.strip_prefix(before)?.strip_suffix(after)?;
            Some(from.replacen('*', matched, 1))
        }
    }
}

// A pattern filing outside `refs/`, which git's fetch drops as a funny refname while
// `@{upstream}` reads what it gives as a ref of that name: `revi*w` filed as `origin/featur*`
// had `@{push}` read `origin/feature` for a branch following `review`, and the force went to
// `feature`. See `get_fetch_map` in git's remote.c.
fn files_outside_refs(spec: &str) -> bool {
    let spec = spec.strip_prefix('+').unwrap_or(spec);
    spec.split_once(':').is_some_and(|(from, to)| {
        !from.starts_with('^') && to.contains('*') && !to.starts_with("refs/")
    })
}

// The ref a destination that is no pattern files into, spelled as git reads it: under `refs/`
// as it is, under it too where it starts `heads/`, `tags/` or `remotes/`, and otherwise a
// branch. Compared as written, a fork filing as `remotes/origin/x` went unseen. See
// `get_local_ref` in git's remote.c.
fn local_ref(to: &str) -> Option<String> {
    if to.is_empty() {
        None
    } else if to.starts_with("refs/") {
        Some(to.to_owned())
    } else if ["heads/", "tags/", "remotes/"]
        .iter()
        .any(|under| to.starts_with(under))
    {
        Some(format!("refs/{to}"))
    } else {
        Some(format!("refs/heads/{to}"))
    }
}

fn tracking(remote: &str, branch: &str) -> String {
    format!("refs/remotes/{remote}/{branch}")
}

// A URL as the lease keeps it, one spelling for each: as it is when that is plain text, and
// escaped whole otherwise, backslashes too. As shown, a URL that is not UTF-8 read the same as
// one spelled with its escapes, and pointed from one to the other the force went there.
fn exact(url: &[u8]) -> String {
    match std::str::from_utf8(url) {
        Ok(text) if !text.contains('\\') => text.to_owned(),
        _ => url.escape_ascii().to_string(),
    }
}
