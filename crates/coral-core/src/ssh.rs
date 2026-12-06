//! How git reaches a server over ssh, layered per repository the way signing is.
//!
//! An ssh key belongs to a repository rather than to a person, for the same reason a signing
//! key does: the same user pushes to work with a company key and to their own account with
//! another. The app level is a default and the repository overrides it, which is exactly how
//! git's own configuration is layered — so the command line and Coral agree.

use std::path::{Path, PathBuf};

use crate::config::{AppConfig, Scope};
use crate::error::CoralError;
use crate::process::{GitCommand, GitRunner};
use crate::repo::RepoLocation;

/// How git is told to reach an ssh server.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "types.ts"))]
#[serde(rename_all = "camelCase")]
pub struct SshConfig {
    /// True when git runs a plain `ssh`, so the running agent decides which key to offer.
    /// False with no `private_key` is a command of the user's own, in `command`.
    pub use_agent: bool,
    /// The private key Coral pinned git to, when it pinned one.
    pub private_key: String,
    /// Its public half. git never needs this; it is what gets uploaded to the host.
    pub public_key: String,
    /// `core.sshCommand`, verbatim, since a user may have written one by hand. Set to nothing
    /// is not the same as not set: git runs it, and fails.
    pub command: Option<String>,
    /// `credential.helper`, so the screen can say which one is answering.
    pub credential_helper: String,
}

impl Default for SshConfig {
    // Nothing set, which is the agent. A derived `false` read as a command set to nothing.
    fn default() -> Self {
        Self {
            use_agent: true,
            private_key: String::new(),
            public_key: String::new(),
            command: None,
            credential_helper: String::new(),
        }
    }
}

/// What a repository's own `core.sshCommand` says.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "types.ts"))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SignsIn {
    /// Nothing of its own, so what every repository uses.
    #[default]
    Inherit,
    /// A plain `ssh` written over whatever every repository uses: the agent and
    /// `~/.ssh/config` choose.
    Agent,
    /// This key and no other, as [`command_for`] pins it.
    Key { path: String },
    /// A command Coral did not write. Run as it is, and never rewritten.
    Command { command: String },
}

/// What this repository sets for itself. `None` means it inherits.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "types.ts"))]
#[serde(rename_all = "camelCase", from = "OverridesOnDisk")]
pub struct SshOverrides {
    pub signs_in: SignsIn,
    pub public_key: Option<String>,
    pub credential_helper: Option<String>,
}

impl SshOverrides {
    /// The key this repository is pinned to, if that is its choice.
    #[must_use]
    pub fn key(&self) -> Option<&str> {
        match &self.signs_in {
            SignsIn::Key { path } => Some(path),
            _ => None,
        }
    }

    /// True when this repository overrides nothing and simply inherits.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.signs_in == SignsIn::Inherit
            && self.public_key.is_none()
            && self.credential_helper.is_none()
    }
}

// The overrides as `profiles.json` may hold them: 1.9.4 wrote a `privateKey` alone, 1.9.5
// added `useAgent` beside it, and both are still read.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct OverridesOnDisk {
    #[serde(default)]
    signs_in: Option<SignsIn>,
    #[serde(default)]
    private_key: Option<String>,
    #[serde(default)]
    use_agent: bool,
    #[serde(default)]
    public_key: Option<String>,
    #[serde(default)]
    credential_helper: Option<String>,
}

impl From<OverridesOnDisk> for SshOverrides {
    fn from(disk: OverridesOnDisk) -> Self {
        let signs_in = disk.signs_in.unwrap_or_else(|| {
            match disk.private_key.filter(|k| !k.is_empty()) {
                // The agent won over a key named beside it.
                _ if disk.use_agent => SignsIn::Agent,
                Some(path) => SignsIn::Key { path },
                None => SignsIn::Inherit,
            }
        });
        Self {
            signs_in,
            public_key: disk.public_key,
            credential_helper: disk.credential_helper,
        }
    }
}

/// An ssh command in the environment Coral was started with, which git reads beside its config.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "types.ts"))]
#[serde(tag = "variable")]
pub enum InheritedSsh {
    /// Run instead of what either level sets.
    #[serde(rename = "GIT_SSH_COMMAND")]
    Command { command: String },
    /// Run, as a program rather than through the shell, where neither level sets a command.
    #[serde(rename = "GIT_SSH")]
    Program { program: String },
}

/// Which of the two variables git will look at, given their values.
///
/// Set but empty still counts: git reads either as soon as it is set, and an empty one is
/// what then fails.
#[must_use]
pub fn inherited(
    command: Option<std::ffi::OsString>,
    program: Option<std::ffi::OsString>,
) -> Option<InheritedSsh> {
    let text = |v: std::ffi::OsString| v.to_string_lossy().into_owned();
    command
        .map(|c| InheritedSsh::Command { command: text(c) })
        .or_else(|| program.map(|p| InheritedSsh::Program { program: text(p) }))
}

/// Ssh as it stands for one repository: what will happen, what it inherits, what it sets.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "types.ts"))]
#[serde(rename_all = "camelCase")]
pub struct SshScopes {
    pub effective: SshConfig,
    pub global: SshConfig,
    pub local: SshOverrides,
    pub inherited: Option<InheritedSsh>,
    /// The remotes git reaches over ssh here: the ones a key can be tried against.
    pub remotes: Vec<String>,
}

impl SshScopes {
    /// What git will run to reach an ssh server here, as a shell line, in git's own order:
    /// `GIT_SSH_COMMAND`, then `core.sshCommand`, then `GIT_SSH`, then `ssh`.
    ///
    /// `GIT_SSH` is a program git runs without a shell, so it is quoted as one word here.
    #[must_use]
    pub fn runs(&self) -> String {
        match (&self.inherited, &self.effective.command) {
            (Some(InheritedSsh::Command { command }), _) | (_, Some(command)) => command.clone(),
            (Some(InheritedSsh::Program { program }), None) => crate::process::shell_word(program),
            (None, None) => "ssh".to_owned(),
        }
    }
}

// How long a key test may take. A server that stalls while signing in, or a `ProxyCommand`
// that never returns, held the pane's test, and `coral ssh-test`, for ever: `ConnectTimeout`
// covers only reaching the server, and only OpenSSH reads it.
const TEST_LIMIT: std::time::Duration = std::time::Duration::from_secs(60);

/// The key to try against a repository's ssh remotes.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "types.ts"))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum KeyToTry {
    /// What git would use here now, from either level or the environment.
    AsConfigured,
    /// Whatever the agent and `~/.ssh/config` offer.
    Agent,
    /// This key alone, saved anywhere or not.
    Key { path: String },
    /// A command of the user's own from either level, run as it is.
    Command { command: String },
}

/// How trying a key against one remote ended.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "types.ts"))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SshVerdict {
    /// Signed in and read it. `head` is the branch its HEAD names, when it names one.
    Reads { head: Option<String> },
    /// Signed in, as an account that cannot read this repository: the wrong key for it.
    CannotRead,
    /// The server took none of the keys offered, or there was none to offer.
    Refused,
    /// The server would take a key ssh could not sign with: the agent refused it, or it needs
    /// a passphrase.
    CouldNotSign,
    /// Never got as far as offering a key.
    NoConnection,
    /// Failed through a program whose keys Coral cannot see.
    Failed,
    /// Signed in, then nothing more came back before the test was stopped.
    Stalled,
    /// Offered a key, and the server had not answered it when ssh was stopped.
    Unanswered,
    /// The server would take the key, and ssh had not signed with it when it was stopped: a
    /// security key waiting for a touch, or an agent waiting for a confirmation.
    StillSigning,
    /// Reached over something other than ssh, so there is no key to try.
    NotSsh,
}

/// One remote, tried.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "types.ts"))]
#[serde(rename_all = "camelCase")]
pub struct SshTest {
    pub remote: String,
    pub url: String,
    /// What git was told to run, before Coral asked it to log.
    pub command: String,
    pub connections: Vec<crate::sshlog::SshConnection>,
    pub verdict: SshVerdict,
    /// git's own account of a failure; empty when it read the repository.
    pub detail: String,
}

/// One private key on disk, found in `~/.ssh` or chosen from anywhere.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "types.ts"))]
#[serde(rename_all = "camelCase")]
pub struct SshKey {
    /// The private key's path, which is what `core.sshCommand` names.
    pub path: String,
    /// The public half, when it is beside the private one.
    pub public_path: Option<String>,
    /// The comment at the end of the public key, usually `user@host`.
    pub comment: String,
    /// `ssh-ed25519`, `ssh-rsa`, and so on.
    pub kind: String,
    /// Readable by others, which OpenSSH refuses to use ("UNPROTECTED PRIVATE KEY FILE").
    pub too_open: bool,
}

/// Builds the `core.sshCommand` that pins git to one key.
///
/// Both flags are load-bearing, and neither is enough on its own.
///
/// `IdentitiesOnly=yes` stops ssh offering every key the agent holds before the one it was
/// asked for. `-F none` stops the user's own `~/.ssh/config` adding a second key beside it:
/// `-i` and a host block's `IdentityFile` accumulate into one list rather than the first
/// winning, and the agent then reorders that list into whatever order it happens to hold the
/// keys in. Measured against a real host: with a `Host gitlab.com` block naming another key,
/// `ssh -i chosen -o IdentitiesOnly=yes` offered the config's key first and authenticated as
/// the wrong account, silently and every time. That is the exact failure pinning a key exists
/// to prevent, so a pin that cannot override the file has not pinned anything.
///
/// The cost is that a pinned repository does not read `~/.ssh/config` at all — no `ProxyJump`,
/// no per-host `Port`, no `HostName` alias — which is why nothing is written unless a key was
/// actually chosen, and why the interface says so where the choice is made. `none` rather than
/// `/dev/null` because there is no such device on Windows; OpenSSH has understood it since 8.4.
#[must_use]
pub fn command_for(private_key: &str) -> String {
    let home = dirs::home_dir();
    let path = expanded(private_key, home.as_deref());
    format!(
        "ssh -F none -i {} -o IdentitiesOnly=yes",
        crate::process::shell_word(&path)
    )
}

/// A key path with a leading `~` made absolute against `home`.
///
/// Expanded here because the single quotes `shell_word` adds stop the shell doing it. Nothing
/// else is rewritten: the path read back out of the command has to be the one the user chose,
/// or every list would show it as a second, different key.
#[must_use]
pub fn expanded(key: &str, home: Option<&Path>) -> String {
    match (key.strip_prefix('~'), home) {
        (Some(rest), Some(home)) if rest.is_empty() || rest.starts_with(['/', '\\']) => {
            let rest = rest.trim_start_matches(['/', '\\']);
            if rest.is_empty() {
                home.display().to_string()
            } else {
                home.join(rest).display().to_string()
            }
        }
        _ => key.to_owned(),
    }
}

/// Reads the key back out of a `core.sshCommand`, or `None` when it names none.
///
/// The word after a whole `-i`, or run on to it as ssh allows: an `-i` inside a path, as in
/// `gitlab-infra`, is not the flag.
#[must_use]
pub fn key_in_command(command: &str) -> Option<String> {
    let words = words(command);
    let mut words = words.iter();
    while let Some(word) = words.next() {
        let key = match word.strip_prefix("-i") {
            Some("") => words.next()?.as_str(),
            Some(attached) => attached,
            None => continue,
        };
        return (!key.is_empty()).then(|| key.to_owned());
    }
    None
}

/// What a `core.sshCommand` amounts to.
///
/// A key only when the command is Coral's own pin of it, word for word. Anything short of
/// that lets `~/.ssh/config` or the agent offer another key first, and anything the shell
/// reads more into is not the path it seems to name: shown as a key, either was tested as the
/// pin it is not. Set but empty is a command too, the one git runs, which fails.
#[must_use]
pub fn signs_in(command: Option<&str>) -> SignsIn {
    let Some(command) = command else {
        return SignsIn::Inherit;
    };
    if words(command) == ["ssh"] {
        return SignsIn::Agent;
    }
    match key_in_command(command) {
        Some(path) if command == command_for(&path) => SignsIn::Key { path },
        _ => SignsIn::Command {
            command: command.to_owned(),
        },
    }
}

/// A command line split into words, with the quoting a shell would take off taken off.
///
/// A backslash escapes only a quote, a backslash or a space: the `'\''` that
/// [`crate::process::shell_word`] writes for an apostrophe needs it, and a Windows path typed
/// without quotes keeps its separators.
fn words(command: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut chars = command.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\'' | '"' => {
                let w = word.get_or_insert_with(String::new);
                w.extend(chars.by_ref().take_while(|q| *q != c));
            }
            '\\' if chars
                .peek()
                .is_some_and(|n| matches!(n, '\'' | '"' | '\\' | ' ')) =>
            {
                word.get_or_insert_with(String::new).extend(chars.next());
            }
            c if c.is_whitespace() => words.extend(word.take()),
            c => word.get_or_insert_with(String::new).push(c),
        }
    }
    words.extend(word);
    words
}

/// Every key pair in a directory, usually `~/.ssh`.
///
/// Paired by name: a private key is the file whose `.pub` sits beside it. Reading the private
/// halves is deliberately avoided — the public file says everything the screen shows, and
/// nothing here should be opening a secret it does not need.
#[must_use]
pub fn keys_in(dir: &Path) -> Vec<SshKey> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut keys = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("pub") {
            continue;
        }
        let private = path.with_extension("");
        if !private.is_file() {
            continue;
        }
        let (kind, comment) = described_by(&path);
        keys.push(SshKey {
            path: private.display().to_string(),
            public_path: Some(path.display().to_string()),
            comment,
            kind,
            too_open: too_open(&private),
        });
    }
    keys.sort_by(|a, b| a.path.cmp(&b.path));
    keys
}

/// The kind and comment a public key file states. The body between them is skipped.
fn described_by(public: &Path) -> (String, String) {
    let text = std::fs::read_to_string(public).unwrap_or_default();
    let mut parts = text.split_whitespace();
    let kind = parts.next().unwrap_or_default().to_owned();
    let comment = parts.nth(1).unwrap_or_default().to_owned();
    (kind, comment)
}

/// Describes one file the user chose as their private key, wherever it is.
///
/// Only the first line of the private file is read, to tell a key from anything else; the
/// kind and comment come from the `.pub` beside it when there is one. Nothing runs
/// `ssh-keygen -y`, which would stop to ask for the passphrase of an encrypted key.
///
/// # Errors
/// [`CoralError::Refused`] saying what is wrong with the file: missing, the public half with no
/// private one beside it, a `PuTTY` key, or not a private key at all.
pub fn key_at(chosen: &Path) -> Result<SshKey, CoralError> {
    // Reads as "cannot use that key: <why>".
    let refuse = |detail: String| CoralError::Refused {
        label: "use that key",
        detail,
    };
    // A typed `~/.ssh/...` means what it would at a shell, and what `command_for` will write.
    let home = dirs::home_dir();
    let chosen = PathBuf::from(expanded(&chosen.to_string_lossy(), home.as_deref()));
    let private = private_half(&chosen).map_err(refuse)?;
    let head = first_line(&private).map_err(refuse)?;
    let kind_from_header = header_kind(&head).ok_or_else(|| {
        refuse(if head.starts_with("PuTTY-User-Key-File") {
            format!(
                "{} is a PuTTY key. Open it in PuTTYgen and use Conversions → Export OpenSSH key, \
                 then choose the exported file",
                private.display()
            )
        } else {
            format!("{} is not a private key", private.display())
        })
    })?;

    let public = sibling_pub(&private);
    let (kind, comment) = match public.as_deref() {
        Some(public) => described_by(public),
        None => (kind_from_header.to_owned(), String::new()),
    };
    Ok(SshKey {
        path: private.display().to_string(),
        public_path: public.map(|p| p.display().to_string()),
        comment,
        kind,
        too_open: too_open(&private),
    })
}

/// The private file for a choice, forgiving the common slip of picking `key.pub`.
fn private_half(chosen: &Path) -> Result<PathBuf, String> {
    if !chosen.is_file() {
        return Err(format!("{} does not exist", chosen.display()));
    }
    if chosen.extension().and_then(|e| e.to_str()) != Some("pub") {
        return Ok(chosen.to_path_buf());
    }
    let private = chosen.with_extension("");
    if private.is_file() {
        Ok(private)
    } else {
        Err(format!(
            "{} is the public half of a key; choose the private file it was made with",
            chosen.display()
        ))
    }
}

fn first_line(path: &Path) -> Result<String, String> {
    use std::io::Read;
    let mut head = Vec::with_capacity(256);
    std::fs::File::open(path)
        .and_then(|f| f.take(4096).read_to_end(&mut head))
        .map_err(|e| format!("{} could not be read: {e}", path.display()))?;
    let text = String::from_utf8_lossy(&head);
    Ok(text
        .trim_start_matches('\u{feff}')
        .lines()
        .next()
        .unwrap_or_default()
        .trim()
        .to_owned())
}

/// The kind a PEM header names, or `None` when the line is not a private key's header.
fn header_kind(line: &str) -> Option<&'static str> {
    let label = line.strip_prefix("-----BEGIN ")?.strip_suffix("-----")?;
    match label {
        "OPENSSH PRIVATE KEY" | "PRIVATE KEY" | "ENCRYPTED PRIVATE KEY" => Some("private key"),
        "RSA PRIVATE KEY" => Some("ssh-rsa"),
        "EC PRIVATE KEY" => Some("ecdsa"),
        "DSA PRIVATE KEY" => Some("ssh-dss"),
        _ => None,
    }
}

fn sibling_pub(private: &Path) -> Option<PathBuf> {
    let mut name = private.file_name()?.to_os_string();
    name.push(".pub");
    let public = private.with_file_name(name);
    public.is_file().then_some(public)
}

#[cfg(unix)]
fn too_open(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|m| m.permissions().mode() & 0o077 != 0)
}

/// Windows has no mode bits; Git for Windows' ssh does not check the file's ACL either.
#[cfg(not(unix))]
fn too_open(_: &Path) -> bool {
    false
}

/// Where ssh keys live for this user: `~/.ssh`, or `%USERPROFILE%\.ssh` on Windows, where
/// `HOME` is usually not set at all.
#[must_use]
pub fn default_directory() -> PathBuf {
    dirs::home_dir().unwrap_or_default().join(".ssh")
}

/// Creates an ed25519 key pair at `path`.
///
/// ed25519 rather than RSA: it is the default `ssh-keygen` itself now offers, every host Coral
/// speaks to accepts it, and the key is short enough to read. The passphrase may be empty,
/// which is the user's decision to make.
///
/// # Errors
/// [`CoralError::Refused`] with `ssh-keygen`'s own message, which explains a path that already
/// exists or a directory that cannot be written far better than anything invented here.
pub async fn generate(path: &Path, comment: &str, passphrase: &str) -> Result<SshKey, CoralError> {
    if path.exists() {
        return Err(CoralError::Refused {
            label: "ssh",
            detail: format!("{} already exists; choose another name", path.display()),
        });
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }

    // Hidden the same way every git child is; on Windows a console subsystem child opens a
    // window whether or not it writes to it.
    let mut built = std::process::Command::new("ssh-keygen");
    built
        .args(["-t", "ed25519", "-N", passphrase, "-C", comment, "-f"])
        .arg(path);
    crate::process::hide_console(&mut built);

    let out = tokio::process::Command::from(built)
        .output()
        .await
        .map_err(|e| CoralError::Refused {
            label: "ssh",
            detail: format!("could not run ssh-keygen: {e}"),
        })?;

    if !out.status.success() {
        return Err(CoralError::Refused {
            label: "ssh",
            detail: String::from_utf8_lossy(&out.stderr).trim().to_owned(),
        });
    }

    let public = path.with_extension("pub");
    let text = std::fs::read_to_string(&public).unwrap_or_default();
    let mut parts = text.split_whitespace();
    Ok(SshKey {
        path: path.display().to_string(),
        public_path: Some(public.display().to_string()),
        kind: parts.next().unwrap_or("ssh-ed25519").to_owned(),
        comment: parts.nth(1).unwrap_or(comment).to_owned(),
        too_open: false,
    })
}

impl RepoLocation {
    /// Reads the ssh settings at every level.
    ///
    /// # Errors
    /// Propagates git failures other than the absent key `git config` reports with exit 1.
    pub async fn ssh_scopes(
        &self,
        runner: &GitRunner,
        app: AppConfig<'_>,
    ) -> Result<SshScopes, CoralError> {
        let effective = self.read_ssh(runner, Scope::Effective(app)).await?;
        let global = self.read_ssh(runner, Scope::App(app)).await?;

        let at = Scope::Repository;
        let local_command = self.config_get(runner, at, "core.sshCommand").await?;
        let local = SshOverrides {
            signs_in: signs_in(local_command.as_deref()),
            public_key: self.config_get(runner, at, "coral.sshPublicKey").await?,
            credential_helper: self.config_get(runner, at, "credential.helper").await?,
        };

        Ok(SshScopes {
            effective,
            global,
            local,
            inherited: inherited(
                std::env::var_os("GIT_SSH_COMMAND"),
                std::env::var_os("GIT_SSH"),
            ),
            remotes: self
                .remotes(runner)
                .await?
                .into_iter()
                .filter(crate::remote::Remote::over_ssh)
                .map(|r| r.name)
                .collect(),
        })
    }

    /// Sets the app-level defaults every repository inherits.
    ///
    /// # Errors
    /// Propagates git failures.
    pub async fn set_ssh_global(
        &self,
        runner: &GitRunner,
        app: AppConfig<'_>,
        config: &SshConfig,
    ) -> Result<(), CoralError> {
        self.save_ssh(runner, Scope::App(app), &app_fields(config), None)
            .await
    }

    /// Saves a form of the app-level settings: only what `edited` changes from `read`, what
    /// the form was filled from. A setting changed elsewhere since is left as it now is.
    ///
    /// # Errors
    /// Propagates git failures.
    pub async fn edit_ssh_global(
        &self,
        runner: &GitRunner,
        app: AppConfig<'_>,
        read: &SshConfig,
        edited: &SshConfig,
    ) -> Result<(), CoralError> {
        let read = app_fields(read);
        self.save_ssh(runner, Scope::App(app), &app_fields(edited), Some(&read))
            .await
    }

    /// Sets what this repository overrides. A `None` field clears the override.
    ///
    /// # Errors
    /// Propagates git failures.
    pub async fn set_ssh_local(
        &self,
        runner: &GitRunner,
        overrides: &SshOverrides,
    ) -> Result<(), CoralError> {
        self.save_ssh(runner, Scope::Repository, &local_fields(overrides), None)
            .await
    }

    /// Saves a form of this repository's overrides, as [`Self::edit_ssh_global`] does.
    ///
    /// # Errors
    /// Propagates git failures.
    pub async fn edit_ssh_local(
        &self,
        runner: &GitRunner,
        read: &SshOverrides,
        edited: &SshOverrides,
    ) -> Result<(), CoralError> {
        let read = local_fields(read);
        self.save_ssh(
            runner,
            Scope::Repository,
            &local_fields(edited),
            Some(&read),
        )
        .await
    }

    // Writes what changes, once none of it is read from a file the level includes. With what
    // a form read, only what it changes: the form sends back every setting it shows, and one
    // changed in a terminal since it was filled is the newer word on that setting.
    //
    // `credential.helper` is a list git asks in turn, and the form shows its last entry: a
    // save of anything else wrote that entry over the whole list, and an empty entry clearing
    // the system's helpers, as Git Credential Manager writes it, went with the rest.
    async fn save_ssh(
        &self,
        runner: &GitRunner,
        at: Scope<'_>,
        form: &Fields<'_>,
        read: Option<&Fields<'_>>,
    ) -> Result<(), CoralError> {
        let changes = self.ssh_changes(runner, at, form, read).await?;
        if let Some(NewCommand(command)) = changes.command {
            self.config_put(runner, at, "core.sshCommand", command.as_deref())
                .await?;
        }
        if changes.public_key {
            self.config_put(runner, at, "coral.sshPublicKey", form.public_key)
                .await?;
        }
        if let Some(OldHelper(was)) = changes.helper {
            self.config_swap(runner, at, "credential.helper", was.as_deref(), form.helper)
                .await?;
        }
        Ok(())
    }

    /// Refuses, writing nothing, what [`Self::edit_ssh_local`] would refuse.
    ///
    /// # Errors
    /// [`CoralError::Refused`] as the save would be; otherwise git failures.
    pub async fn ssh_local_writable(
        &self,
        runner: &GitRunner,
        read: &SshOverrides,
        edited: &SshOverrides,
    ) -> Result<(), CoralError> {
        let read = local_fields(read);
        let form = local_fields(edited);
        self.ssh_changes(runner, Scope::Repository, &form, Some(&read))
            .await
            .map(|_| ())
    }

    // What a save changes, once it is known none of it would be refused.
    async fn ssh_changes(
        &self,
        runner: &GitRunner,
        at: Scope<'_>,
        form: &Fields<'_>,
        read: Option<&Fields<'_>>,
    ) -> Result<SshChanges, CoralError> {
        let command = match read {
            Some(read) if read.signs_in == form.signs_in => None,
            _ => self.command_to_write(runner, at, &form.signs_in).await?,
        };
        let public_now = self.config_get(runner, at, "coral.sshPublicKey").await?;
        // A field emptied in the form is asked for, and refused where an include would bring
        // the path back with the next read.
        let public_key = read.is_none_or(|read| shown(read.public_key) != shown(form.public_key))
            && shown(public_now.as_deref()) != shown(form.public_key)
            && (shown(form.public_key).is_some()
                || read.is_some()
                || self.clearable(runner, at, "coral.sshPublicKey").await?);
        let helper = self.helper_change(runner, at, form, read).await?;
        let drops_all = matches!(helper, Some(OldHelper(None))) && form.helper.is_none();
        let changing: Vec<(&str, bool)> = [
            (
                "core.sshCommand",
                command.is_some(),
                matches!(command, Some(None)),
            ),
            ("coral.sshPublicKey", public_key, form.public_key.is_none()),
            // Cleared only when the whole list goes: one entry swapped for none leaves the rest.
            ("credential.helper", helper.is_some(), drops_all),
        ]
        .into_iter()
        .filter_map(|(key, changes, clears)| changes.then_some((key, clears)))
        .collect();
        self.config_writable(runner, at, &changing).await?;
        Ok(SshChanges {
            command: command.map(NewCommand),
            public_key,
            helper,
        })
    }

    // The entry of `credential.helper` a save changes, `OldHelper(None)` for the whole list
    // when the form's helper is gone too, or nothing when the helper stays as it is.
    async fn helper_change(
        &self,
        runner: &GitRunner,
        at: Scope<'_>,
        form: &Fields<'_>,
        read: Option<&Fields<'_>>,
    ) -> Result<Option<OldHelper>, CoralError> {
        if read.is_some_and(|read| shown(read.helper) == shown(form.helper)) {
            return Ok(None);
        }
        // A repository told to follow the app level drops every helper it lists, whether by
        // Inherit or by its field emptied: an empty one left ahead of the rest still turns the
        // app level's away. See gitcredentials(7). Only those its own file lists: one a file it
        // includes lists is that file's, and asking to clear it refused following the app level
        // whole. The field emptied in the form is refused where the helper it showed is one, as
        // an emptied public key is: the save said it was done while git went on asking it. And
        // where git asks another last since, which the form never showed and the clear dropped.
        if matches!(at, Scope::Repository) && form.helper.is_none() {
            if let Some(read) = read {
                self.last_entry_is_own(runner, at, "credential.helper", read.helper)
                    .await?;
            }
            let own = self.config_sets(runner, at, "credential.helper").await?;
            return Ok(own.then_some(OldHelper(None)));
        }
        let now = self.config_get(runner, at, "credential.helper").await?;
        if shown(now.as_deref()) == shown(form.helper) {
            return Ok(None);
        }
        // The entry changed is the one the form showed: one a terminal added after it since is
        // the newer word, and the change went in its place while the one replaced stayed. A
        // form that showed none replaces none, and the helper goes after the list.
        let was = match read {
            Some(read) => read.helper.map(str::to_owned),
            None => now,
        };
        Ok(Some(OldHelper(was)))
    }

    // Whether a clear at `at` reaches `key`: at the repository, only what its own files set.
    // One only a file it includes sets is that file's, and stays; asking to clear it refused
    // the whole save, the repository's own pinned key left in place. Only for what git runs
    // nothing by: a command an include sets is what git signs in with once the own is gone.
    async fn clearable(
        &self,
        runner: &GitRunner,
        at: Scope<'_>,
        key: &str,
    ) -> Result<bool, CoralError> {
        Ok(!matches!(at, Scope::Repository) || self.config_sets(runner, at, key).await?)
    }

    // The `core.sshCommand` that says `choice`, `None` to unset it, unless the one there says it
    // already, or the choice is a command of the user's own, which is only ever kept.
    //
    // Saving the form for another setting sends back what it read, and writing that out
    // again in Coral's words turned a command written by hand into a different one. At the
    // app level the agent is saying nothing, and a plain `ssh` there, written over a
    // system-wide command, says the same and stays.
    async fn command_to_write(
        &self,
        runner: &GitRunner,
        at: Scope<'_>,
        choice: &SignsIn,
    ) -> Result<Option<Option<String>>, CoralError> {
        let command = match choice {
            // The form sends back the command it read, and one changed or unset since, in a
            // terminal, is the newer word.
            SignsIn::Command { .. } => return Ok(None),
            SignsIn::Inherit => None,
            SignsIn::Agent => Some("ssh".to_owned()),
            SignsIn::Key { path } if path.trim().is_empty() => None,
            SignsIn::Key { path } => Some(command_for(path)),
        };
        // The working tree's own `config.worktree` is read over the file a save writes, and a
        // save that left it said it was done while its command went on being used: changed, it
        // is refused and says where the command is.
        if matches!(at, Scope::Repository)
            && self.config_worktree_sets(runner, "core.sshCommand").await?
        {
            return Ok(Some(command));
        }
        let now = self.config_get(runner, at, "core.sshCommand").await?;
        let says = match (at, signs_in(now.as_deref())) {
            (Scope::App(_), SignsIn::Agent) => SignsIn::Inherit,
            (_, says) => says,
        };
        Ok((says != *choice).then_some(command))
    }

    /// Tries `key` against `remote`: signs in and lists its HEAD, the least that proves the
    /// account can read it. Changes nothing, saved settings included.
    ///
    /// `ls-remote` starts one ssh, so telling it to log here is enough; no relay is needed,
    /// and this works where there is none.
    ///
    /// # Errors
    /// An unknown host key, for the window to ask about and try again; and git failures that
    /// are not about the remote, such as a repository that has gone.
    pub async fn test_ssh(
        &self,
        runner: &GitRunner,
        remote: &crate::remote::Remote,
        key: &KeyToTry,
    ) -> Result<SshTest, CoralError> {
        self.test_ssh_within(runner, remote, key, TEST_LIMIT).await
    }

    async fn test_ssh_within(
        &self,
        runner: &GitRunner,
        remote: &crate::remote::Remote,
        key: &KeyToTry,
        limit: std::time::Duration,
    ) -> Result<SshTest, CoralError> {
        let url = std::iter::once(&remote.fetch_url)
            .chain(&remote.push_urls)
            .find(|url| crate::remote::over_ssh(url));
        let command = match key {
            KeyToTry::AsConfigured => self.ssh_scopes(runner, AppConfig::default()).await?.runs(),
            KeyToTry::Agent => "ssh".to_owned(),
            KeyToTry::Key { path } => command_for(path),
            KeyToTry::Command { command } => command.clone(),
        };
        let mut test = SshTest {
            remote: remote.name.clone(),
            url: url.unwrap_or(&remote.fetch_url).clone(),
            command,
            connections: Vec::new(),
            verdict: SshVerdict::NotSsh,
            detail: String::new(),
        };
        if url.is_none() {
            return Ok(test);
        }
        let logs = tempfile::tempdir()?;
        let log = logs.path().join("ssh.log");
        // Dropping the run stops git and, on Unix, the ssh under it, which share a process
        // group. Windows has no such group here: only git is stopped, and an ssh still waiting
        // under it is left to end on its own.
        let listed = tokio::time::timeout(
            limit,
            runner.output(
                GitCommand::network("ls-remote", self.display_path())
                    // A URL that starts with a dash is otherwise an option: `--upload-pack=`
                    // runs what follows it.
                    .args(["ls-remote", "--symref", "--end-of-options"])
                    .arg(&test.url)
                    .arg("HEAD")
                    .env("GIT_SSH_COMMAND", logged(&test.command, &log)),
            ),
        )
        .await;
        let mut signing = false;
        if let Ok(bytes) = std::fs::read(&log) {
            let said = String::from_utf8_lossy(&bytes);
            test.connections = crate::sshlog::parse(&said);
            signing = crate::sshlog::signing_at_the_end(&said);
        }
        judged(test, listed.map_err(|_| limit), signing)
    }

    async fn read_ssh(&self, runner: &GitRunner, at: Scope<'_>) -> Result<SshConfig, CoralError> {
        read_in(runner, self.display_path(), at).await
    }
}

/// The app-level settings, which every repository inherits; read where there may be none.
///
/// What a clone, or a repository made under a profile with no key of its own, starts with.
///
/// # Errors
/// Propagates git failures other than an unset key or a global file never written.
pub async fn app_level(
    runner: &GitRunner,
    dir: &Path,
    app: AppConfig<'_>,
) -> Result<SshConfig, CoralError> {
    read_in(runner, dir, Scope::App(app)).await
}

async fn read_in(runner: &GitRunner, dir: &Path, at: Scope<'_>) -> Result<SshConfig, CoralError> {
    let get = |key| crate::config::get_in(runner, dir, at, key);
    let command = get("core.sshCommand").await?;
    let (use_agent, private_key) = match signs_in(command.as_deref()) {
        SignsIn::Inherit | SignsIn::Agent => (true, String::new()),
        SignsIn::Key { path } => (false, path),
        SignsIn::Command { .. } => (false, String::new()),
    };
    Ok(SshConfig {
        use_agent,
        private_key,
        public_key: get("coral.sshPublicKey").await?.unwrap_or_default(),
        command,
        credential_helper: get("credential.helper").await?.unwrap_or_default(),
    })
}

fn none_if_empty(value: &str) -> Option<&str> {
    if value.is_empty() { None } else { Some(value) }
}

// What a save writes: the command, or `None` to leave it; whether the public half; and the
// helper entry to put the new one in place of, when there is one to change.
struct SshChanges {
    command: Option<NewCommand>,
    public_key: bool,
    helper: Option<OldHelper>,
}

// The `core.sshCommand` a save writes; `None` unsets it.
struct NewCommand(Option<String>);

// The `credential.helper` entry a new one goes in place of; `None` is the end of the list, or
// the whole of it for a save that drops the helper.
struct OldHelper(Option<String>);

// One level's settings, in the shape both levels' forms come down to.
struct Fields<'a> {
    signs_in: SignsIn,
    public_key: Option<&'a str>,
    helper: Option<&'a str>,
}

fn app_fields(config: &SshConfig) -> Fields<'_> {
    // Using the agent means saying nothing, not saying something else: an empty
    // `core.sshCommand` would still shadow whatever the user set by hand.
    let signs_in = if config.use_agent {
        SignsIn::Inherit
    } else if !config.private_key.is_empty() {
        SignsIn::Key {
            path: config.private_key.clone(),
        }
    } else {
        // The command goes back as it was read, and is kept only when it is the user's own:
        // Coral's pin of a key whose field was cleared is no key at all.
        match signs_in(config.command.as_deref()) {
            own @ SignsIn::Command { .. } => own,
            _ => SignsIn::Inherit,
        }
    };
    Fields {
        signs_in,
        public_key: none_if_empty(&config.public_key),
        helper: none_if_empty(&config.credential_helper),
    }
}

// Unlike the app level, the agent here has to be said: saying nothing would inherit the app's
// key.
fn local_fields(overrides: &SshOverrides) -> Fields<'_> {
    Fields {
        signs_in: overrides.signs_in.clone(),
        public_key: overrides.public_key.as_deref(),
        helper: overrides.credential_helper.as_deref(),
    }
}

// A setting as the form shows it, where set to nothing reads as not set.
fn shown(value: Option<&str>) -> Option<String> {
    value.filter(|v| !v.is_empty()).map(str::to_owned)
}

/// The command a key test runs: `command`, logging into `log` when it is OpenSSH.
///
/// The options straight after the program, where they win over the same ones later in the
/// command or in the config, as ssh takes the first. The level as an option rather than `-v`,
/// which ssh would hand on to a `ProxyJump` to print into git's output. No shared connection,
/// or a test would ride on a master already signed in and try no key at all. Then a bounded
/// wait for a host that never answers, after the command, so one it sets wins.
fn logged(command: &str, log: &Path) -> String {
    if !is_ssh(command) {
        return command.to_owned();
    }
    let command = command.trim_start();
    let (program, rest) = command
        .split_once(char::is_whitespace)
        .unwrap_or((command, ""));
    format!(
        "{program} -o LogLevel=DEBUG1 -o ControlPath=none -E {} {rest} -o ConnectTimeout=15",
        crate::process::shell_word(&log.display().to_string())
    )
}

/// Whether a command runs OpenSSH, which understands the `-o LogLevel -E` the test adds.
fn is_ssh(command: &str) -> bool {
    let program = command
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .trim_matches(['\'', '"']);
    Path::new(program)
        .file_stem()
        .is_some_and(|stem| stem == "ssh")
}

/// The branch `ls-remote --symref` says HEAD points at: `ref: refs/heads/main\tHEAD`.
fn head_named(listed: &str) -> Option<String> {
    listed.lines().find_map(|line| {
        let target = line.strip_prefix("ref: ")?.strip_suffix("\tHEAD")?;
        Some(
            target
                .strip_prefix("refs/heads/")
                .unwrap_or(target)
                .to_owned(),
        )
    })
}

// The test with its verdict, from how the listing ended: read, refused, or stopped at `limit`.
fn judged(
    mut test: SshTest,
    listed: Result<Result<crate::process::GitOutput, CoralError>, std::time::Duration>,
    signing: bool,
) -> Result<SshTest, CoralError> {
    match listed {
        Ok(Ok(out)) => {
            test.verdict = SshVerdict::Reads {
                head: head_named(&String::from_utf8_lossy(&out.stdout)),
            };
        }
        Ok(Err(CoralError::GitExit { stderr, .. })) => {
            test.verdict = verdict_of(test.connections.last());
            test.detail = stderr;
        }
        Ok(Err(other)) => return Err(other),
        Err(limit) => {
            // Refused or turned down, ssh moves on or ends; still on the key it was taken
            // with, it is still signing. Gone on to another key or a password, signing failed.
            if signing
                && let Some(last) = test.connections.last_mut()
                && let crate::sshlog::SshOutcome::CouldNotSign { key } = &last.outcome
            {
                last.outcome = still_on(key.clone());
            }
            test.verdict = stopped(test.connections.last(), is_ssh(&test.command));
            let secs = limit.as_secs();
            test.detail = format!(
                "no answer within {secs} second{}, so the test was stopped",
                if secs == 1 { "" } else { "s" }
            );
        }
    }
    Ok(test)
}

// Where ssh stopped on a key the server would take. The agent may be asking whether to sign,
// a security key waits for a touch, and a PKCS#11 token for its PIN or one; a key from a file
// signs at once, and a passphrase is asked of Coral's askpass, which answers none, so the
// signature had gone and the server was the one not answering. The kind is ssh's
// `sshkey_type`: `ED25519-SK`, `ECDSA-SK`, and their `-CERT`s.
fn still_on(key: crate::sshlog::OfferedKey) -> crate::sshlog::SshOutcome {
    if key.agent || key.token || key.kind.to_ascii_uppercase().contains("-SK") {
        crate::sshlog::SshOutcome::StillSigning { key }
    } else {
        crate::sshlog::SshOutcome::Unanswered { key }
    }
}

// A test stopped at its limit. One whose connection had signed in was let in and then left
// waiting, which says nothing against the key. Nothing logged by ssh is ssh that never got
// as far as offering a key; by a program that logs nothing, it says nothing.
fn stopped(last: Option<&crate::sshlog::SshConnection>, logs: bool) -> SshVerdict {
    match verdict_of(last) {
        SshVerdict::CannotRead => SshVerdict::Stalled,
        SshVerdict::Failed if logs => SshVerdict::NoConnection,
        other => other,
    }
}

// What a failed listing comes to, from how its connection ended.
fn verdict_of(last: Option<&crate::sshlog::SshConnection>) -> SshVerdict {
    use crate::sshlog::SshOutcome;
    match last.map(|c| &c.outcome) {
        Some(
            SshOutcome::SignedIn { .. } | SshOutcome::SignedInWithout { .. } | SshOutcome::Reused,
        ) => SshVerdict::CannotRead,
        Some(SshOutcome::Refused) => SshVerdict::Refused,
        Some(SshOutcome::CouldNotSign { .. }) => SshVerdict::CouldNotSign,
        Some(SshOutcome::NoAnswer { .. }) => SshVerdict::NoConnection,
        Some(SshOutcome::Unanswered { .. }) => SshVerdict::Unanswered,
        Some(SshOutcome::StillSigning { .. }) => SshVerdict::StillSigning,
        None => SshVerdict::Failed,
    }
}

#[cfg(test)]
mod tests {
    use super::{Path, logged};

    // A repository with one ssh remote, and that remote.
    #[cfg(unix)]
    async fn an_ssh_remote() -> (
        crate::testutil::TestRepo,
        crate::process::GitRunner,
        crate::repo::RepoLocation,
        crate::remote::Remote,
    ) {
        let repo = crate::testutil::TestRepo::new()
            .write("a.txt", "a")
            .commit("first");
        repo.git([
            "remote",
            "add",
            "origin",
            "ssh://git@example.invalid/team/x.git",
        ]);
        let runner = crate::process::GitRunner::discover().await.unwrap();
        let loc = crate::repo::RepoLocation::discover(&runner, repo.path())
            .await
            .unwrap();
        let remote = loc.remotes(&runner).await.unwrap().remove(0);
        (repo, runner, loc, remote)
    }

    // An `ssh` that writes `lines` to the log it is given and then hangs, as the command to
    // run it by.
    #[cfg(unix)]
    fn an_ssh_that_hangs_after(bin: &Path, lines: &[&str]) -> super::KeyToTry {
        let ssh = bin.join("ssh");
        let said = lines
            .iter()
            .map(|l| format!(" '{l}'"))
            .collect::<Vec<_>>()
            .concat();
        crate::testutil::executable(
            &ssh,
            format!(
                "#!/bin/sh\n\
                 while [ $# -gt 0 ]; do [ \"$1\" = -E ] && log=$2; shift; done\n\
                 printf '%s\\n'{said} > \"$log\"\n\
                 exec sleep 30\n"
            ),
        );
        super::KeyToTry::Command {
            command: crate::process::shell_word(&ssh.display().to_string()),
        }
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_key_test_that_gets_no_answer_is_stopped() {
        use super::SshVerdict;
        // A server that stalls while signing in, a `ProxyCommand` that never returns: nothing
        // bounded the test, and the pane waited on it for ever.
        let (_repo, runner, loc, remote) = an_ssh_remote().await;
        let bin = tempfile::tempdir().unwrap();
        let hangs = an_ssh_that_hangs_after(bin.path(), &[]);

        let started = std::time::Instant::now();
        let test = loc
            .test_ssh_within(&runner, &remote, &hangs, std::time::Duration::from_secs(1))
            .await
            .unwrap();

        assert!(started.elapsed().as_secs() < 10, "{:?}", started.elapsed());
        // Nothing logged: ssh never got as far as offering a key, which says "Could not
        // connect", not that a program hid which key it offered.
        assert_eq!(test.verdict, SshVerdict::NoConnection);
        assert!(
            test.detail.contains("no answer within 1 second"),
            "{}",
            test.detail
        );
    }

    /// A program that is not ssh logs nothing however far it got, so its silence says nothing
    /// about connecting: it was reported as "Could not connect".
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_program_that_hides_its_keys_is_not_said_to_have_failed_to_connect() {
        use super::{KeyToTry, SshVerdict};
        let (_repo, runner, loc, remote) = an_ssh_remote().await;
        let hangs = KeyToTry::Command {
            command: "sleep 30 #".to_owned(),
        };

        let test = loc
            .test_ssh_within(&runner, &remote, &hangs, std::time::Duration::from_secs(1))
            .await
            .unwrap();

        assert_eq!(test.verdict, SshVerdict::Failed);
        assert!(test.detail.contains("no answer within"), "{}", test.detail);
    }

    /// A server slow to answer a key was reported as one that refused it: "The server refused
    /// every key offered", for a key it would have taken.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_key_test_stopped_before_the_server_answered_says_so() {
        use super::SshVerdict;
        let (_repo, runner, loc, remote) = an_ssh_remote().await;
        let bin = tempfile::tempdir().unwrap();
        let waits = an_ssh_that_hangs_after(
            bin.path(),
            &[
                "debug1: Connecting to example.invalid [192.0.2.1] port 22.",
                "debug1: Offering public key: /k/id ED25519 SHA256:abc explicit",
            ],
        );

        let test = loc
            .test_ssh_within(&runner, &remote, &waits, std::time::Duration::from_secs(2))
            .await
            .unwrap();

        assert_eq!(test.verdict, SshVerdict::Unanswered, "{test:?}");
    }

    /// A server that let the key in and then said nothing more was reported as one that
    /// signed in an account that cannot read the repository: the wrong key, it said.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_key_test_stopped_after_signing_in_says_so() {
        use super::SshVerdict;
        let (_repo, runner, loc, remote) = an_ssh_remote().await;
        let bin = tempfile::tempdir().unwrap();
        let stalls = an_ssh_that_hangs_after(
            bin.path(),
            &[
                "debug1: Connecting to example.invalid [192.0.2.1] port 22.",
                "debug1: Offering public key: /k/id ED25519 SHA256:abc explicit",
                "debug1: Server accepts key: /k/id ED25519 SHA256:abc explicit",
                "Authenticated to example.invalid ([192.0.2.1]:22) using \"publickey\".",
            ],
        );

        let test = loc
            .test_ssh_within(&runner, &remote, &stalls, std::time::Duration::from_secs(2))
            .await
            .unwrap();

        assert_eq!(test.connections.len(), 1, "{test:?}");
        assert_eq!(test.verdict, SshVerdict::Stalled);
    }

    /// A key the server would take, and ssh still signing with it when the test stopped: a
    /// security key waiting for a touch. It was reported as the agent refusing the key, or
    /// a passphrase nobody typed.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_key_test_stopped_while_signing_says_so() {
        use super::SshVerdict;
        let (_repo, runner, loc, remote) = an_ssh_remote().await;
        let bin = tempfile::tempdir().unwrap();
        let signing = an_ssh_that_hangs_after(
            bin.path(),
            &[
                "debug1: Connecting to example.invalid [192.0.2.1] port 22.",
                "debug1: Offering public key: /k/id ED25519-SK SHA256:abc explicit",
                "debug1: Server accepts key: /k/id ED25519-SK SHA256:abc explicit",
            ],
        );

        let test = loc
            .test_ssh_within(
                &runner,
                &remote,
                &signing,
                std::time::Duration::from_secs(2),
            )
            .await
            .unwrap();

        assert_eq!(test.verdict, SshVerdict::StillSigning, "{test:?}");
        // The line about the connection agrees: it said ssh could not sign.
        let said = test
            .connections
            .last()
            .map(super::super::sshlog::SshConnection::summary);
        let said = said.unwrap_or_default();
        assert!(said.contains("still signing"), "{said}");
        assert!(!said.contains("could not sign"), "{said}");
    }

    /// A key from a file signs at once, and nothing in the test waits on a passphrase, so ssh
    /// stopped there had sent its signature and the server had not answered. It was put down to
    /// a security key waiting for a touch.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_key_test_stopped_after_a_file_key_was_taken_says_the_server_did_not_answer() {
        use super::SshVerdict;
        let (_repo, runner, loc, remote) = an_ssh_remote().await;
        let bin = tempfile::tempdir().unwrap();
        let waiting = an_ssh_that_hangs_after(
            bin.path(),
            &[
                "debug1: Connecting to example.invalid [192.0.2.1] port 22.",
                "debug1: Offering public key: /k/id ED25519 SHA256:abc explicit",
                "debug1: Server accepts key: /k/id ED25519 SHA256:abc explicit",
            ],
        );

        let test = loc
            .test_ssh_within(
                &runner,
                &remote,
                &waiting,
                std::time::Duration::from_secs(2),
            )
            .await
            .unwrap();

        assert_eq!(test.verdict, SshVerdict::Unanswered, "{test:?}");
        let said = test
            .connections
            .last()
            .map(super::super::sshlog::SshConnection::summary)
            .unwrap_or_default();
        assert!(!said.contains("still signing"), "{said}");
    }

    /// A key on a PKCS#11 token signs on the token, which may wait for its PIN or a touch, as
    /// a PIV key set to need one does: still signing, where it read as the server not
    /// answering.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_key_test_stopped_while_a_token_signs_says_so() {
        use super::SshVerdict;
        let (_repo, runner, loc, remote) = an_ssh_remote().await;
        let bin = tempfile::tempdir().unwrap();
        let touching = an_ssh_that_hangs_after(
            bin.path(),
            &[
                "debug1: Connecting to example.invalid [192.0.2.1] port 22.",
                "debug1: Offering public key: /usr/lib/opensc-pkcs11.so ECDSA SHA256:abc token",
                "debug1: Server accepts key: /usr/lib/opensc-pkcs11.so ECDSA SHA256:abc token",
            ],
        );

        let test = loc
            .test_ssh_within(
                &runner,
                &remote,
                &touching,
                std::time::Duration::from_secs(2),
            )
            .await
            .unwrap();

        assert_eq!(test.verdict, SshVerdict::StillSigning, "{test:?}");
    }

    /// The agent signs, and may be asking whether to: still signing, whatever the key.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_key_test_stopped_while_the_agent_signs_says_so() {
        use super::SshVerdict;
        let (_repo, runner, loc, remote) = an_ssh_remote().await;
        let bin = tempfile::tempdir().unwrap();
        let confirming = an_ssh_that_hangs_after(
            bin.path(),
            &[
                "debug1: Connecting to example.invalid [192.0.2.1] port 22.",
                "debug1: Offering public key: work ED25519 SHA256:abc agent",
                "debug1: Server accepts key: work ED25519 SHA256:abc agent",
            ],
        );

        let test = loc
            .test_ssh_within(
                &runner,
                &remote,
                &confirming,
                std::time::Duration::from_secs(2),
            )
            .await
            .unwrap();

        assert_eq!(test.verdict, SshVerdict::StillSigning, "{test:?}");
    }

    /// Stopped after ssh had heard the server turn the key down and gone on to a password: it
    /// read as a key the server had not answered.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_key_test_stopped_at_a_password_says_the_key_was_refused() {
        use super::SshVerdict;
        let (_repo, runner, loc, remote) = an_ssh_remote().await;
        let bin = tempfile::tempdir().unwrap();
        let asking = an_ssh_that_hangs_after(
            bin.path(),
            &[
                "debug1: Connecting to example.invalid [192.0.2.1] port 22.",
                "debug1: Next authentication method: publickey",
                "debug1: Offering public key: /k/id ED25519 SHA256:abc explicit",
                "debug1: Authentications that can continue: publickey,password",
                "debug1: Next authentication method: password",
            ],
        );

        let test = loc
            .test_ssh_within(&runner, &remote, &asking, std::time::Duration::from_secs(2))
            .await
            .unwrap();

        assert_eq!(test.verdict, SshVerdict::Refused, "{test:?}");
    }

    /// Stopped after signing with the key the server would take failed and ssh went on to the
    /// next: it is not still signing with it, as the connection's own summary says.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_key_test_stopped_after_signing_failed_is_not_still_signing() {
        use super::SshVerdict;
        let (_repo, runner, loc, remote) = an_ssh_remote().await;
        let bin = tempfile::tempdir().unwrap();
        let next = an_ssh_that_hangs_after(
            bin.path(),
            &[
                "debug1: Connecting to example.invalid [192.0.2.1] port 22.",
                "debug1: Offering public key: /k/sk ED25519-SK SHA256:abc explicit agent",
                "debug1: Server accepts key: /k/sk ED25519-SK SHA256:abc explicit agent",
                "sign_and_send_pubkey: signing failed for ED25519-SK \"/k/sk\" from agent: agent refused operation",
                "debug1: Offering public key: /k/other ED25519 SHA256:def agent",
            ],
        );

        let test = loc
            .test_ssh_within(&runner, &remote, &next, std::time::Duration::from_secs(2))
            .await
            .unwrap();

        assert_eq!(test.verdict, SshVerdict::CouldNotSign, "{test:?}");
    }

    /// Signing failed and ssh went on to a password, where it waits: it is not still signing.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_key_test_stopped_at_a_password_after_signing_failed_is_not_still_signing() {
        use super::SshVerdict;
        let (_repo, runner, loc, remote) = an_ssh_remote().await;
        let bin = tempfile::tempdir().unwrap();
        let asking = an_ssh_that_hangs_after(
            bin.path(),
            &[
                "debug1: Connecting to example.invalid [192.0.2.1] port 22.",
                "debug1: Offering public key: /k/sk ED25519-SK SHA256:abc explicit agent",
                "debug1: Server accepts key: /k/sk ED25519-SK SHA256:abc explicit agent",
                "sign_and_send_pubkey: signing failed for ED25519-SK \"/k/sk\" from agent: agent refused operation",
                "debug1: Next authentication method: password",
            ],
        );

        let test = loc
            .test_ssh_within(&runner, &remote, &asking, std::time::Duration::from_secs(2))
            .await
            .unwrap();

        assert_eq!(test.verdict, SshVerdict::CouldNotSign, "{test:?}");
    }

    #[test]
    fn a_key_test_logs_and_never_rides_on_a_shared_connection() {
        // Found by review: with a master already open, testing the agent said "reads it" while
        // offering no key at all.
        let run = logged(
            "ssh -F none -i '/k/bob' -o ControlMaster=auto",
            Path::new("/t/ssh.log"),
        );
        assert!(
            run.starts_with("ssh -o LogLevel=DEBUG1 -o ControlPath=none -E '/t/ssh.log' -F none"),
            "{run}"
        );
        assert!(run.ends_with("-o ConnectTimeout=15"), "{run}");
        assert_eq!(
            logged("plink -batch", Path::new("/t/ssh.log")),
            "plink -batch"
        );
    }
}
