//! What an action's ssh did, written into its repository's activity log.
//!
//! The relay leaves a log per connection in the action's trail. This reads them once the
//! action is over and says, a line each, which keys ssh offered and which one signed in: read
//! afterwards rather than as they happen, so a cancelled action still says how far it got.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, PoisonError};

use coral_core::config::AppConfig;
use coral_core::process::GitRunner;
use coral_core::relay::SshTrail;
use coral_core::remote::Remote;
use coral_core::repo::RepoLocation;
use coral_core::sshlog::{SshConnection, SshOutcome};

use crate::activity::{self, Level};

/// How much of an action's ssh is worth a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Watch {
    /// Every connection, and a word when ssh ran where it could not be seen: what somebody
    /// asked a repository to fetch, pull or push.
    Everything,
    /// Only what went wrong, and a key that changed: a fetch nobody asked for, which would
    /// otherwise say the same thing every few minutes.
    Changes,
    /// Every connection and nothing more: work that does not set out to reach a server, as a
    /// checkout's LFS can, or a clone, which has no repository yet to say how it is set up.
    Connections,
}

/// How each repository last signed in to each account, so a background fetch says so only
/// when that changes. By repository, because two of them pinned to different keys for the same
/// host is the case this exists for, and one entry between them would change every time.
static LAST: LazyLock<Mutex<HashMap<(String, String), String>>> = LazyLock::new(Mutex::default);

/// A trail for one action, or none when its directory could not be made: the action then runs
/// unwatched rather than not at all.
#[must_use]
pub fn start() -> Option<SshTrail> {
    SshTrail::new()
        .inspect_err(|e| tracing::warn!(error = %e, "no ssh trail; the action runs unwatched"))
        .ok()
}

/// One line per connection the action made, to go before the line that ends it.
pub async fn record(repo: &str, trail: Option<&SshTrail>, watch: Watch) {
    let Some(trail) = trail else {
        return;
    };
    let connections = trail.connections();
    if connections.is_empty() {
        if watch != Watch::Everything {
            return;
        }
        let note = if trail.quiet() {
            Some(QUIET.to_owned())
        } else {
            unwatched(repo, trail.relayed()).await
        };
        if let Some(note) = note {
            activity::note(repo, Level::Info, note);
        }
        return;
    }
    for (level, line) in lines(repo, &connections, watch) {
        activity::note(repo, level, line);
    }
}

/// Said when ssh was asked to log below INFO, where the relay leaves it alone: see
/// `coral_core::relay`.
pub const QUIET: &str = "ssh: ssh is set to log only errors (LogLevel ERROR or quieter), so \
                         Coral left it alone, and which key it offered is not known.";

/// The lines for one repository's connections, as `watch` filters them.
#[must_use]
pub fn lines(repo: &str, connections: &[SshConnection], watch: Watch) -> Vec<(Level, String)> {
    let mut said = Vec::new();
    for connection in connections {
        let level = level_of(&connection.outcome);
        let changed = remember(repo, connection);
        if watch == Watch::Changes && level == Level::Info && !changed {
            continue;
        }
        said.push((level, connection.summary()));
    }
    said
}

fn level_of(outcome: &SshOutcome) -> Level {
    match outcome {
        SshOutcome::SignedIn { .. } | SshOutcome::SignedInWithout { .. } | SshOutcome::Reused => {
            Level::Info
        }
        SshOutcome::Refused
        | SshOutcome::CouldNotSign { .. }
        | SshOutcome::NoAnswer { .. }
        | SshOutcome::Unanswered { .. }
        | SshOutcome::StillSigning { .. } => Level::Warn,
    }
}

/// Keeps how this connection signed in, and says whether that differs from last time.
fn remember(repo: &str, connection: &SshConnection) -> bool {
    let how = match &connection.outcome {
        SshOutcome::SignedIn { key } if key.fingerprint.is_empty() => key.name.clone(),
        SshOutcome::SignedIn { key } => key.fingerprint.clone(),
        SshOutcome::SignedInWithout { method } => method.clone(),
        _ => return false,
    };
    let account = format!(
        "{}@{}:{}",
        connection.user.as_deref().unwrap_or_default(),
        connection.host,
        connection.port.unwrap_or(22)
    );
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    last.insert((repo.to_owned(), account), how.clone()) != Some(how)
}

/// Why nothing was logged for a repository that reaches a remote over ssh, when there is a
/// reason worth saying.
async fn unwatched(repo: &str, relayed: bool) -> Option<String> {
    let runner = GitRunner::discover().await.ok()?;
    let loc = RepoLocation::discover(&runner, std::path::Path::new(repo))
        .await
        .ok()?;
    let remotes = loc.remotes(&runner).await.ok()?;
    if !remotes.iter().any(Remote::over_ssh) {
        return None;
    }
    let scopes = loc.ssh_scopes(&runner, AppConfig::default()).await.ok()?;
    unwatched_note(&scopes.runs(), relayed)
}

/// What to say when no connection was seen, given what git runs for ssh.
///
/// Where the relay cannot stand in front of ssh, which is Windows, that is the configured key.
/// Where it can, an empty trail means ssh was not used at all, unless git runs it by its path,
/// which goes around the relay.
#[must_use]
pub fn unwatched_note(runs: &str, relayed: bool) -> Option<String> {
    use coral_core::ssh::{SignsIn, key_in_command, signs_in};
    let chooses = match (signs_in(Some(runs)), key_in_command(runs)) {
        (SignsIn::Key { path }, _) => format!("which pins {path}"),
        // Without Coral's pin around it, ssh offers the key named among any others it finds.
        (_, Some(key)) => format!(
            "which names {key}, but lets the ssh agent and ~/.ssh/config offer other keys too"
        ),
        (_, None) => "which leaves the key to the ssh agent and ~/.ssh/config".to_owned(),
    };
    if !relayed {
        return Some(format!(
            "ssh: Coral cannot see which key ssh offers on this system. git runs `{runs}`, \
             {chooses}."
        ));
    }
    let program = runs
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .trim_matches(['\'', '"']);
    if program == "ssh" {
        return None;
    }
    Some(format!(
        "ssh: git runs `{runs}`, which Coral cannot see into, so which key it offered is not \
         known; {chooses}."
    ))
}
