use coral_core::process::GitRunner;
use coral_core::repo::RepoLocation;
use coral_core::signing::{
    AppConfig, SigningConfig, SigningFormat, SigningKey, SigningOverrides, SigningScopes,
    generate_key, list_keys,
};

use crate::commands::IpcError;

async fn located(path: &str) -> Result<(GitRunner, RepoLocation), IpcError> {
    let runner = GitRunner::discover().await?;
    let loc = RepoLocation::discover(&runner, std::path::Path::new(path)).await?;
    Ok((runner, loc))
}

/// Signing at every level for a repository.
///
/// # Errors
/// Propagates git failures.
#[tauri::command]
pub async fn signing_read(path: String) -> Result<SigningScopes, IpcError> {
    let (runner, loc) = located(&path).await?;
    Ok(loc.signing_scopes(&runner, AppConfig::default()).await?)
}

/// Sets the app-level defaults every repository inherits: only what `config` changes from
/// `read`, what the form was filled from, or all of it with none.
///
/// # Errors
/// Propagates git failures.
#[tauri::command]
pub async fn signing_set_app(
    path: String,
    config: SigningConfig,
    read: Option<SigningConfig>,
) -> Result<SigningScopes, IpcError> {
    let (runner, loc) = located(&path).await?;
    let app = AppConfig::default();
    match &read {
        Some(read) => loc.edit_signing_global(&runner, app, read, &config).await?,
        None => loc.set_signing_global(&runner, app, &config).await?,
    }
    Ok(loc.signing_scopes(&runner, app).await?)
}

/// Sets what this repository overrides, as `signing_set_app` does. A `null` field clears that
/// override; `shown` is the format the form shows, which what it sets is for.
///
/// # Errors
/// Propagates git failures.
#[tauri::command]
pub async fn signing_set_repo(
    path: String,
    overrides: SigningOverrides,
    read: Option<SigningOverrides>,
    shown: SigningFormat,
) -> Result<SigningScopes, IpcError> {
    let (runner, loc) = located(&path).await?;
    // Not the format in force now: one set in a terminal since the form was filled had the
    // program it showed filed under another format's name, over a program it never showed.
    // Nor the repository's own, which the working tree's `config.worktree` may override.
    match &read {
        Some(read) => {
            loc.edit_signing_local(&runner, read, &overrides, shown)
                .await?;
        }
        None => loc.set_signing_local(&runner, &overrides, shown).await?,
    }
    Ok(loc.signing_scopes(&runner, AppConfig::default()).await?)
}

/// The keys that could sign, for a format.
///
/// # Errors
/// [`coral_core::CoralError::Refused`] when the program is missing or refuses, which is worth
/// showing: it is usually a program name that is wrong.
#[tauri::command]
pub async fn signing_keys(
    format: SigningFormat,
    program: String,
) -> Result<Vec<SigningKey>, IpcError> {
    Ok(list_keys(format, &program).await?)
}

/// Creates a signing key from the repository's configured identity.
///
/// # Errors
/// [`coral_core::CoralError::Refused`] with gpg's own message, and when the repository has no
/// name or email to put on the key.
#[tauri::command]
pub async fn signing_generate(
    path: String,
    program: String,
    passphrase: String,
) -> Result<SigningKey, IpcError> {
    let (runner, loc) = located(&path).await?;
    let name = loc.config_value(&runner, "user.name").await?;
    let email = loc.config_value(&runner, "user.email").await?;
    Ok(generate_key(
        &program,
        &name,
        &email,
        &secrecy::SecretString::from(passphrase),
    )
    .await?)
}
