//! Telling the window when the repository changed underneath it.
//!
//! Everything a user can do in Coral they can also do in the terminal beside it, and a client
//! that only notices its own writes shows the wrong branch until something else happens to
//! reload. The engine already classifies and debounces the file events; this carries them
//! across the IPC boundary and makes sure only one repository is watched at a time.

// Tauri requires `State` by value in a command signature; it is a handle, not the data.
#![allow(clippy::needless_pass_by_value)]

use coral_core::process::GitRunner;
use coral_core::repo::RepoLocation;
use coral_core::watch::RepoWatcher;
use tauri::Emitter as _;

use crate::commands::IpcError;

/// The event the window listens on.
pub const EVENT: &str = "repo://changed";

/// Which watch is current.
///
/// A counter rather than a handle: the watcher lives inside the task that reads from it, so
/// stopping one means telling that task it is no longer the current one. Storing the watcher
/// here instead would need the receiver taken out of it, and dropping the watcher while its
/// task still held the receiver is what leaves a thread blocked forever.
///
/// The task is woken by the change, not left to notice it at its repository's next event: a
/// watch holds an inotify instance and a watch per directory from a budget the whole user
/// shares, and one left until a quiet repository changed kept them after every tab switch.
pub struct Watchers {
    generation: tokio::sync::watch::Sender<u64>,
}

impl Default for Watchers {
    fn default() -> Self {
        Self {
            generation: tokio::sync::watch::Sender::new(0),
        }
    }
}

impl Watchers {
    /// Makes a new watch the current one, which ends every other.
    #[must_use]
    pub fn take_over(&self) -> Turn {
        let mut me = 0;
        self.generation.send_modify(|g| {
            *g += 1;
            me = *g;
        });
        Turn {
            me,
            current: self.generation.subscribe(),
        }
    }

    /// Ends the current watch and starts none.
    pub fn stop(&self) {
        self.generation.send_modify(|g| *g += 1);
    }
}

/// One watch's time as the current one.
pub struct Turn {
    me: u64,
    current: tokio::sync::watch::Receiver<u64>,
}

impl Turn {
    #[must_use]
    pub fn is_current(&self) -> bool {
        *self.current.borrow() == self.me
    }

    /// Returns once another watch has taken over or watching has stopped.
    pub async fn ended(&mut self) {
        let me = self.me;
        // An error is the sender gone with the app, which ends the watch as surely.
        let _ = self.current.wait_for(|g| *g != me).await;
    }
}

/// What starting a watch reports back.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Watching {
    /// False when the worktree could not be watched, so the window knows to refresh on focus.
    pub complete: bool,
    /// Why, when it could not.
    pub detail: Option<String>,
}

/// Watches one repository, replacing whatever was being watched before.
///
/// # Errors
/// Propagates git failures from opening the repository, and [`coral_core::CoralError::Io`] when
/// even the git directory cannot be watched.
#[tauri::command]
pub async fn watch_repo(
    app: tauri::AppHandle,
    watchers: tauri::State<'_, Watchers>,
    path: String,
) -> Result<Watching, IpcError> {
    // The turn is taken before anything is awaited: a stop, or a newer watch, that comes
    // while this one is still finding its repository has to end it, not be overtaken by it.
    let mut turn = watchers.take_over();
    let runner = GitRunner::discover().await?;
    let loc = RepoLocation::discover(&runner, std::path::Path::new(&path)).await?;
    if !turn.is_current() {
        return Ok(Watching {
            complete: true,
            detail: None,
        });
    }

    let mut watcher = RepoWatcher::start(&loc)?;
    let degraded = watcher.degraded();
    // Taken before the loop, so the first event is measured against the repository as it is
    // now rather than against nothing.
    let mut seen = loc.fingerprint(&runner).await.unwrap_or_default();

    tauri::async_runtime::spawn(async move {
        // Owning the watcher here is what keeps it alive; the loop ends when a newer watch has
        // taken over, when the sender is dropped, or when the window has gone.
        loop {
            let change = tokio::select! {
                // First, so a change already queued is not reported once the turn is over.
                biased;
                () = turn.ended() => return,
                change = watcher.recv() => match change {
                    Some(change) => change,
                    None => return,
                },
            };
            // A file was written, which is not the same as the repository being different. A
            // build under an ignored directory and git refreshing its own index both look like
            // change, and reloading the window for either is what made it flicker.
            let change = match loc.narrow(&runner, &mut seen, change).await {
                Ok(Some(change)) => change,
                Ok(None) => continue,
                // Reporting the event unnarrowed is the safe way to be wrong: a redraw nobody
                // needed costs a flicker, and a change nobody heard about leaves the window
                // showing something that is no longer true.
                Err(e) => {
                    tracing::warn!(error = %e, "could not tell what changed; reloading anyway");
                    change
                }
            };
            // Debug, not info: this is one line per real change and the activity log the
            // window shows keeps only the last few hundred entries.
            tracing::debug!(?change, "the repository changed");
            // The event names no repository, so one from a watch overtaken while it narrowed
            // would reload whichever is on screen.
            if !turn.is_current() || app.emit(EVENT, change).is_err() {
                return;
            }
        }
    });

    Ok(Watching {
        complete: degraded.is_none(),
        detail: degraded,
    })
}

/// Stops watching. Closing a repository should not leave a thread reading its directory.
///
/// # Errors
/// Never; the signature is a `Result` because every command in this layer is one.
#[tauri::command]
#[allow(clippy::unused_async)]
pub async fn unwatch_repo(watchers: tauri::State<'_, Watchers>) -> Result<(), IpcError> {
    watchers.stop();
    Ok(())
}
