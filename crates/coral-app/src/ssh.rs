use coral_core::config::AppConfig;
use coral_core::process::GitRunner;
use coral_core::repo::RepoLocation;
use coral_core::ssh::{KeyToTry, SshConfig, SshKey, SshOverrides, SshScopes, SshTest, SshVerdict};
use coral_core::sshlog::SshOutcome;

use crate::commands::IpcError;

async fn located(path: &str) -> Result<(GitRunner, RepoLocation), IpcError> {
    let runner = GitRunner::discover().await?;
    let loc = RepoLocation::discover(&runner, std::path::Path::new(path)).await?;
    Ok((runner, loc))
}

/// The ssh settings at every level for a repository.
///
/// # Errors
/// Propagates git failures.
#[tauri::command]
pub async fn ssh_read(path: String) -> Result<SshScopes, IpcError> {
    let (runner, loc) = located(&path).await?;
    Ok(loc.ssh_scopes(&runner, AppConfig::default()).await?)
}

/// The app-level defaults alone, for a form with no repository open to read them through.
///
/// # Errors
/// Propagates git failures.
#[tauri::command]
pub async fn ssh_read_app() -> Result<SshConfig, IpcError> {
    let runner = GitRunner::discover().await?;
    // Any directory will do: `--global` reads the user's file and nothing in a repository.
    let anywhere = std::env::temp_dir();
    Ok(coral_core::ssh::app_level(&runner, &anywhere, AppConfig::default()).await?)
}

/// Sets the app-level defaults every repository inherits: only what `config` changes from
/// `read`, what the form was filled from, or all of it with none.
///
/// # Errors
/// Propagates git failures.
#[tauri::command]
pub async fn ssh_set_app(
    path: String,
    config: SshConfig,
    read: Option<SshConfig>,
) -> Result<SshScopes, IpcError> {
    let (runner, loc) = located(&path).await?;
    let app = AppConfig::default();
    match &read {
        Some(read) => loc.edit_ssh_global(&runner, app, read, &config).await?,
        None => loc.set_ssh_global(&runner, app, &config).await?,
    }
    Ok(loc.ssh_scopes(&runner, app).await?)
}

/// Sets what this repository overrides, as `ssh_set_app` does. A `null` field clears that
/// override.
///
/// # Errors
/// Propagates git failures.
#[tauri::command]
pub async fn ssh_set_repo(
    path: String,
    overrides: SshOverrides,
    read: Option<SshOverrides>,
) -> Result<SshScopes, IpcError> {
    let (runner, loc) = located(&path).await?;
    match &read {
        Some(read) => loc.edit_ssh_local(&runner, read, &overrides).await?,
        None => loc.set_ssh_local(&runner, &overrides).await?,
    }
    Ok(loc.ssh_scopes(&runner, AppConfig::default()).await?)
}

/// Every key pair in the user's ssh directory.
///
/// # Errors
/// Never; an unreadable directory lists nothing rather than failing, because a machine with no
/// keys yet is the normal case on this screen.
#[tauri::command]
#[allow(clippy::unused_async)]
pub async fn ssh_keys() -> Result<Vec<SshKey>, IpcError> {
    Ok(coral_core::ssh::keys_in(
        &coral_core::ssh::default_directory(),
    ))
}

/// Describes one file the user chose as a private key, wherever it lives.
///
/// # Errors
/// [`coral_core::CoralError::Refused`] saying why the file cannot be used as one.
#[tauri::command]
#[allow(clippy::unused_async)]
pub async fn ssh_key_at(path: String) -> Result<SshKey, IpcError> {
    Ok(coral_core::ssh::key_at(std::path::Path::new(&path))?)
}

/// The folder a key picker opens in.
///
/// # Errors
/// Never.
#[tauri::command]
#[allow(clippy::unused_async)]
pub async fn ssh_directory() -> Result<String, IpcError> {
    Ok(coral_core::ssh::default_directory().display().to_string())
}

/// Creates an ed25519 key pair.
///
/// # Errors
/// [`coral_core::CoralError::Refused`] with `ssh-keygen`'s own message, which explains a path
/// that already exists or a directory that cannot be written.
#[tauri::command]
pub async fn ssh_generate(
    name: String,
    comment: String,
    passphrase: String,
) -> Result<SshKey, IpcError> {
    let at = coral_core::ssh::default_directory().join(name);
    Ok(coral_core::ssh::generate(&at, &comment, &passphrase).await?)
}

/// Reads a public key file, so its text can be copied and pasted into a host's settings.
///
/// # Errors
/// [`coral_core::CoralError::Io`] when the file cannot be read.
#[tauri::command]
#[allow(clippy::unused_async)]
pub async fn ssh_public_key(path: String) -> Result<String, IpcError> {
    let text = std::fs::read_to_string(&path).map_err(coral_core::CoralError::Io)?;
    Ok(text.trim().to_owned())
}

/// Lets ssh accept this key for this host the next time it asks, for as long as the app runs.
///
/// ssh records the key in its own `known_hosts` once it has accepted it, so the trust outlasts
/// this process without Coral writing anything itself.
///
/// # Errors
/// [`coral_core::CoralError::Refused`] when the fingerprint is not one ssh prints.
#[tauri::command]
#[allow(clippy::unused_async)]
pub async fn ssh_trust_host_key(host: String, fingerprint: String) -> Result<(), IpcError> {
    let fingerprint = coral_core::hostkey::Fingerprint::parse(&fingerprint).ok_or_else(|| {
        coral_core::CoralError::Refused {
            label: "trust that host",
            detail: format!("{fingerprint} is not a fingerprint ssh prints"),
        }
    })?;
    coral_core::hostkey::trust(&host, fingerprint);
    Ok(())
}

/// Tries a key against each of a repository's remotes, or the one named, without saving it.
///
/// Logged like any other operation, a line for each connection and one for what it came to,
/// so the log says which key reached which repository.
///
/// # Errors
/// [`coral_core::CoralError::UnknownHostKey`] for the window to ask about and try again, and
/// git failures that are not about a remote.
#[tauri::command]
pub async fn ssh_test(
    path: String,
    remote: Option<String>,
    key: KeyToTry,
) -> Result<Vec<SshTest>, IpcError> {
    let (runner, loc) = located(&path).await?;
    let remotes: Vec<_> = loc
        .remotes(&runner)
        .await?
        .into_iter()
        .filter(|r| remote.as_ref().is_none_or(|named| &r.name == named))
        .collect();
    let label = match &key {
        KeyToTry::AsConfigured => "Test the configured ssh key".to_owned(),
        KeyToTry::Agent => "Test the ssh agent's keys".to_owned(),
        KeyToTry::Key { path } => format!("Test ssh key {path}"),
        KeyToTry::Command { command } => format!("Test the ssh command {command}"),
    };
    let entry = crate::activity::started(&path, &label);
    let mut tested = Vec::new();
    for remote in &remotes {
        match loc.test_ssh(&runner, remote, &key).await {
            Ok(test) => {
                noted(&path, &test);
                tested.push(test);
            }
            Err(e) => {
                entry.failed(&e.to_string());
                return Err(e.into());
            }
        }
    }
    entry.finished();
    Ok(tested)
}

fn noted(path: &str, test: &SshTest) {
    use crate::activity::{Level, note};
    for connection in &test.connections {
        let level = if matches!(connection.outcome, SshOutcome::SignedIn { .. }) {
            Level::Info
        } else {
            Level::Warn
        };
        note(
            path,
            level,
            format!("{}: {}", test.remote, connection.summary()),
        );
    }
    let (level, said) = verdict_said(&test.verdict);
    note(path, level, format!("{}: {said}", test.remote));
}

/// What one remote's test came to, in the log's words.
#[must_use]
pub fn verdict_said(verdict: &SshVerdict) -> (crate::activity::Level, String) {
    use crate::activity::Level;
    match verdict {
        SshVerdict::Reads { head: Some(head) } => (
            Level::Info,
            format!("signed in and can read it; HEAD is {head}."),
        ),
        SshVerdict::Reads { head: None } => (Level::Info, "signed in and can read it.".to_owned()),
        SshVerdict::CannotRead => (
            Level::Warn,
            "signed in, as an account that cannot read this repository.".to_owned(),
        ),
        SshVerdict::Refused => (Level::Warn, "the server refused every key.".to_owned()),
        SshVerdict::CouldNotSign => (
            Level::Warn,
            "the server would take the key, but ssh could not sign with it.".to_owned(),
        ),
        SshVerdict::NoConnection => (Level::Warn, "could not connect.".to_owned()),
        SshVerdict::Failed => (Level::Warn, "failed.".to_owned()),
        SshVerdict::Unanswered => (
            Level::Warn,
            "offered a key, and the server had not answered it when ssh was stopped.".to_owned(),
        ),
        SshVerdict::Stalled => (
            Level::Warn,
            "signed in, then the server stopped answering.".to_owned(),
        ),
        SshVerdict::StillSigning => (
            Level::Warn,
            "the server would take the key, and ssh was still signing with it when stopped: a \
             security key waiting for a touch, or an agent asking for a confirmation."
                .to_owned(),
        ),
        SshVerdict::NotSsh => (
            Level::Info,
            "not reached over ssh, so no key to try.".to_owned(),
        ),
    }
}
