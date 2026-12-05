use std::fmt::Write as _;
use std::path::Path;

use coral_core::CoralError;
use coral_core::process::GitRunner;
use coral_core::relay::SshTrail;
use coral_core::remote::{PullMode, PushOpts, PushResult, Remote};
use coral_core::repo::RepoLocation;
use coral_core::ssh::{KeyToTry, SshTest, SshVerdict};
use coral_core::sshlog::SshConnection;

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Mode {
    /// Refuse unless the local branch can fast-forward.
    FfOnly,
    Merge,
    Rebase,
}

impl From<Mode> for PullMode {
    fn from(m: Mode) -> Self {
        match m {
            Mode::FfOnly => Self::FfOnly,
            Mode::Merge => Self::Merge,
            Mode::Rebase => Self::Rebase,
        }
    }
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteList {
    pub remotes: Vec<Remote>,
}

impl crate::output::Human for RemoteList {
    fn human(&self) -> String {
        if self.remotes.is_empty() {
            return "no remotes".to_owned();
        }
        let mut s = format!("{} remotes", self.remotes.len());
        for r in &self.remotes {
            let _ = write!(s, "\n  {:<12} {}", r.name, r.fetch_url);
            if r.push_urls != [r.fetch_url.clone()] {
                for url in &r.push_urls {
                    let _ = write!(s, "\n  {:<12} {url} (push)", "");
                }
            }
        }
        s
    }
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Transfer {
    pub what: String,
    /// Phases git reported, in order, one entry per phase rather than per update.
    pub phases: Vec<String>,
    pub results: Vec<PushResult>,
    /// What each ssh connection did: the keys it offered and the one that signed in.
    pub ssh: Vec<SshConnection>,
}

impl crate::output::Human for Transfer {
    fn human(&self) -> String {
        let mut s = self.what.clone();
        for p in &self.phases {
            let _ = write!(s, "\n  {p}");
        }
        for c in &self.ssh {
            let _ = write!(s, "\n  {}", c.summary());
        }
        for r in &self.results {
            let _ = write!(
                s,
                "\n  {:?} {} -> {} {}",
                r.flag, r.local, r.remote, r.summary
            );
        }
        s
    }
}

async fn open(path: &Path) -> Result<(GitRunner, RepoLocation), CoralError> {
    let runner = GitRunner::discover().await?;
    let loc = RepoLocation::discover(&runner, path).await?;
    Ok((runner, loc))
}

/// As [`open`], with every ssh the runner's git starts logged to a trail of its own. Without
/// one, which a full temporary directory leaves, the transfer runs unwatched.
async fn trailed(path: &Path) -> Result<(GitRunner, RepoLocation, Option<SshTrail>), CoralError> {
    let (runner, loc) = open(path).await?;
    let trail = SshTrail::new().ok();
    let runner = match &trail {
        Some(trail) => runner.with_ssh_trail(trail),
        None => runner,
    };
    Ok((runner, loc, trail))
}

fn connections(trail: Option<&SshTrail>) -> Vec<SshConnection> {
    trail.map(SshTrail::connections).unwrap_or_default()
}

/// The transfer's result, with each ssh connection said on stderr first when it failed: that
/// is when which key was offered matters most, and the error has no room for it.
fn said_if_failed<T>(
    result: Result<T, CoralError>,
    trail: Option<&SshTrail>,
) -> Result<T, CoralError> {
    if result.is_err() {
        for c in connections(trail) {
            eprintln!("{}", c.summary());
        }
    }
    result
}

/// Collects one summary line per completed phase, rather than one per progress update.
#[derive(Default)]
struct Phases(Vec<String>);

impl Phases {
    fn record(&mut self, p: &coral_core::remote::Progress) {
        if p.done {
            let where_ = if p.remote { "remote " } else { "" };
            self.0
                .push(format!("{where_}{}: {}/{}", p.phase, p.current, p.total));
        }
    }
}

/// Lists configured remotes.
///
/// # Errors
/// [`CoralError::NotARepository`], or any git failure.
pub async fn list(path: &Path) -> Result<RemoteList, CoralError> {
    let (runner, loc) = open(path).await?;
    Ok(RemoteList {
        remotes: loc.remotes(&runner).await?,
    })
}

/// Adds, removes, renames or re-points a remote.
///
/// # Errors
/// Propagates git failures.
pub async fn manage(
    path: &Path,
    action: &str,
    name: &str,
    value: Option<&str>,
) -> Result<RemoteList, CoralError> {
    let (runner, loc) = open(path).await?;
    let value = || -> Result<&str, CoralError> {
        value.ok_or_else(|| CoralError::Refused {
            label: "remote",
            detail: format!("{action} needs a value"),
        })
    };
    match action {
        "add" => loc.remote_add(&runner, name, value()?).await?,
        "remove" => loc.remote_remove(&runner, name).await?,
        "rename" => loc.remote_rename(&runner, name, value()?).await?,
        "set-url" => loc.remote_set_url(&runner, name, value()?).await?,
        "prune" => loc.remote_prune(&runner, name).await?,
        other => {
            return Err(CoralError::Refused {
                label: "remote",
                detail: format!("unknown action {other:?}"),
            });
        }
    }
    Ok(RemoteList {
        remotes: loc.remotes(&runner).await?,
    })
}

/// Fetches from one remote, or all of them.
///
/// # Errors
/// Propagates git failures.
pub async fn fetch(
    path: &Path,
    remote: Option<String>,
    prune: bool,
) -> Result<Transfer, CoralError> {
    let (runner, loc, trail) = trailed(path).await?;
    let mut phases = Phases::default();
    let fetched = loc
        .fetch(&runner, remote.as_deref(), prune, |p| phases.record(&p))
        .await;
    said_if_failed(fetched, trail.as_ref())?;
    Ok(Transfer {
        what: format!("fetched {}", remote.as_deref().unwrap_or("all remotes")),
        phases: phases.0,
        results: Vec::new(),
        ssh: connections(trail.as_ref()),
    })
}

/// Fetches more of a shallow clone's history.
///
/// # Errors
/// Propagates git failures, including unshallowing a clone that is not shallow.
pub async fn deepen(
    path: &Path,
    remote: Option<String>,
    how: coral_core::remote::Deepen,
) -> Result<Transfer, CoralError> {
    let (runner, loc, trail) = trailed(path).await?;
    let mut phases = Phases::default();
    let deepened = loc
        .deepen(&runner, remote.as_deref(), how, |p| phases.record(&p))
        .await;
    said_if_failed(deepened, trail.as_ref())?;
    let what = match how {
        coral_core::remote::Deepen::By { commits } => {
            format!("fetched {commits} more commits of history")
        }
        coral_core::remote::Deepen::All => "fetched the rest of the history".to_owned(),
    };
    Ok(Transfer {
        what,
        phases: phases.0,
        results: Vec::new(),
        ssh: connections(trail.as_ref()),
    })
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoFetchSetting {
    /// `None` when the window's own interval applies.
    pub setting: Option<coral_core::autofetch::AutoFetch>,
}

impl crate::output::Human for AutoFetchSetting {
    fn human(&self) -> String {
        use coral_core::autofetch::AutoFetch;
        match self.setting {
            None => "fetched on the window's own interval".to_owned(),
            Some(AutoFetch::Off) => "never fetched automatically".to_owned(),
            Some(AutoFetch::Every { minutes: 1 }) => "fetched every minute".to_owned(),
            Some(AutoFetch::Every { minutes }) => format!("fetched every {minutes} minutes"),
        }
    }
}

/// What to do with this repository's fetch interval.
pub enum AutoFetchChange {
    Show,
    Set(Option<coral_core::autofetch::AutoFetch>),
}

/// How often the window fetches this repository, after changing it when asked to.
///
/// # Errors
/// An interval out of range, or any git failure.
pub async fn auto_fetch(
    path: &Path,
    change: AutoFetchChange,
) -> Result<AutoFetchSetting, CoralError> {
    let (runner, loc) = open(path).await?;
    if let AutoFetchChange::Set(to) = change {
        loc.set_auto_fetch(&runner, to).await?;
    }
    Ok(AutoFetchSetting {
        setting: loc.auto_fetch(&runner).await?,
    })
}

/// Pushes to a remote.
///
/// # Errors
/// Propagates git failures. A rejected ref is reported in the results, not as an error.
pub async fn push(path: &Path, opts: PushOpts) -> Result<Transfer, CoralError> {
    let (runner, loc, trail) = trailed(path).await?;
    let mut phases = Phases::default();
    let pushed = if opts.forces_a_branch() {
        force(&runner, &loc, &opts, &mut phases).await
    } else {
        loc.push(&runner, &opts, |p| phases.record(&p)).await
    };
    let results = said_if_failed(pushed, trail.as_ref())?;
    Ok(Transfer {
        what: "pushed".to_owned(),
        phases: phases.0,
        results,
        ssh: connections(trail.as_ref()),
    })
}

// A branch is forced on what is read here and now, as the window's force is on what it showed:
// the remote must still hold the remote-tracking ref's value, and the branch is sent to its own
// name there.
async fn force(
    runner: &GitRunner,
    loc: &RepoLocation,
    opts: &PushOpts,
    phases: &mut Phases,
) -> Result<Vec<PushResult>, CoralError> {
    let refused = |detail: &str| CoralError::Refused {
        label: "force push",
        detail: detail.to_owned(),
    };
    if opts.tags || opts.delete || opts.set_upstream {
        return Err(refused(
            "a forced push sends one branch and nothing else: not with --tags, --delete or \
             --set-upstream",
        ));
    }
    let plan = loc
        .force_plan(runner, opts.remote.as_deref(), opts.refspec.as_deref())
        .await?
        .ok_or_else(|| {
            refused(
                "nothing to force: name a remote and a branch, or check out a branch that git \
                 pushes to the same name on its remote",
            )
        })?;
    let lease = &plan.lease;
    // The window forces only a branch git's push was turned away from at its own name, as the
    // refusal reads. Here no push has run, so git is asked where it would send the branch: a
    // `remote.<name>.push` mapping or `push.default=upstream` sends it to another name, and
    // forcing its own name there replaced a teammate's branch the push never went near.
    let own = format!("refs/heads/{}", lease.branch);
    let goes = loc
        .push_goes(runner, opts.remote.as_deref(), opts.refspec.as_deref())
        .await?;
    match goes.iter().find(|r| r.local == own) {
        Some(sent) if sent.remote == own => {}
        Some(sent) => {
            return Err(refused(&format!(
                "git pushes {} to {} on {}, not to its own name; a force goes only there",
                lease.branch, sent.remote, lease.remote
            )));
        }
        None => {
            return Err(refused(&format!(
                "git's push here does not send {}",
                lease.branch
            )));
        }
    }
    loc.force_push(runner, lease, |p| phases.record(&p)).await
}

/// Fetches and integrates.
///
/// # Errors
/// Propagates git failures; a stopped merge or rebase is an outcome.
pub async fn pull(
    path: &Path,
    remote: Option<String>,
    mode: Mode,
) -> Result<coral_core::ops::OpOutcome, CoralError> {
    let (runner, loc, trail) = trailed(path).await?;
    // On stderr with carriage returns, as the clone does it: stdout carries the envelope, and
    // a pull of anything large is a wait worth showing.
    let pulled = super::write::journaled(path, "pull", |_, _| {
        loc.pull(&runner, remote.as_deref(), mode.into(), false, |p| {
            eprint!(
                "\r{} {}% ({}/{})\x1b[K",
                p.phase, p.percent, p.current, p.total
            );
        })
    })
    .await;
    // On stderr as well, after the progress, since the outcome has no room for them.
    for c in connections(trail.as_ref()) {
        eprintln!("\r{}\x1b[K", c.summary());
    }
    pulled
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SshTests {
    pub tested: Vec<SshTest>,
}

impl crate::output::Human for SshTests {
    fn human(&self) -> String {
        if self.tested.is_empty() {
            return "no remotes to try a key on".to_owned();
        }
        let mut s = String::new();
        for test in &self.tested {
            if !s.is_empty() {
                s.push('\n');
            }
            let _ = write!(s, "{}: {}", test.remote, verdict_said(&test.verdict));
            for c in &test.connections {
                let _ = write!(s, "\n  {}", c.summary());
            }
        }
        s
    }
}

fn verdict_said(verdict: &SshVerdict) -> String {
    match verdict {
        SshVerdict::Reads { head: Some(head) } => format!("reads it; HEAD is {head}"),
        SshVerdict::Reads { head: None } => "reads it".to_owned(),
        SshVerdict::CannotRead => "signed in, as an account that cannot read it".to_owned(),
        SshVerdict::Refused => "every key refused".to_owned(),
        SshVerdict::CouldNotSign => "the server would take the key; ssh could not sign".to_owned(),
        SshVerdict::NoConnection => "could not connect".to_owned(),
        SshVerdict::Failed => "failed".to_owned(),
        SshVerdict::Stalled => "signed in, then no answer".to_owned(),
        SshVerdict::Unanswered => "offered a key, and had no answer when stopped".to_owned(),
        SshVerdict::StillSigning => {
            "the server would take the key; still signing when stopped".to_owned()
        }
        SshVerdict::NotSsh => "not reached over ssh".to_owned(),
    }
}

/// Tries a key against one remote or all of them, without saving anything.
///
/// # Errors
/// An unknown host key, unless `--trust-host-key` named it; git failures not about a remote.
pub async fn ssh_test(
    path: &Path,
    remote: Option<String>,
    key: KeyToTry,
) -> Result<SshTests, CoralError> {
    let (runner, loc) = open(path).await?;
    let remotes = loc.remotes(&runner).await?;
    if let Some(named) = remote.as_ref()
        && !remotes.iter().any(|r| r.name == *named)
    {
        return Err(CoralError::Refused {
            label: "ssh-test",
            detail: format!("{named} is not a remote of this repository"),
        });
    }
    let mut tested = Vec::new();
    for found in remotes {
        if remote.as_ref().is_none_or(|named| *named == found.name) {
            tested.push(loc.test_ssh(&runner, &found, &key).await?);
        }
    }
    Ok(SshTests { tested })
}
