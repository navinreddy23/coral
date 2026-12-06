//! Commit signing: which key, which program, and whether to sign at all.
//!
//! Coral configures git and gets out of the way. Signing itself is done by git, through the
//! program named in `gpg.program`, so a commit made here is signed exactly as one made at a
//! terminal would be — the same agent, the same pinentry, the same trust decisions.

use std::path::Path;

use secrecy::{ExposeSecret as _, SecretString};

pub use crate::config::AppConfig;

use crate::config::{OPENPGP_PROGRAM, Scope};
use crate::error::CoralError;
use crate::process::GitRunner;
use crate::repo::RepoLocation;

/// The signature format git will produce.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "types.ts"))]
#[serde(rename_all = "lowercase")]
pub enum SigningFormat {
    #[default]
    OpenPgp,
    X509,
    Ssh,
}

impl SigningFormat {
    /// The value git stores in `gpg.format`. `openpgp` is also its default when unset.
    #[must_use]
    pub const fn config_value(self) -> &'static str {
        match self {
            Self::OpenPgp => "openpgp",
            Self::X509 => "x509",
            Self::Ssh => "ssh",
        }
    }

    #[must_use]
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "x509" => Self::X509,
            "ssh" => Self::Ssh,
            _ => Self::OpenPgp,
        }
    }

    /// The program git runs for this format when none is configured.
    #[must_use]
    pub const fn default_program(self) -> &'static str {
        match self {
            Self::OpenPgp => "gpg",
            Self::X509 => "gpgsm",
            Self::Ssh => "ssh-keygen",
        }
    }
}

/// Everything the signing settings screen shows.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "types.ts"))]
#[serde(rename_all = "camelCase")]
pub struct SigningConfig {
    pub format: SigningFormat,
    /// Empty when git's default for the format is in use.
    pub program: String,
    /// `user.signingkey`. Empty when git is left to choose.
    pub key: String,
    pub sign_commits: bool,
    pub sign_tags: bool,
}

/// A key that could sign.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "types.ts"))]
#[serde(rename_all = "camelCase")]
pub struct SigningKey {
    /// What goes in `user.signingkey`: a full fingerprint, or a path for ssh.
    pub id: String,
    /// Who the key belongs to, for the list.
    pub label: String,
    /// Seconds since the epoch, or `None` for a key that does not expire.
    pub expires: Option<i64>,
    /// True when it has expired already, which is why it is still listed rather than dropped.
    pub expired: bool,
}

/// What this repository sets for itself.
///
/// `None` means the repository says nothing and the app-level setting applies. That is a
/// different state from a value that happens to match, and the difference is what lets a
/// setting be cleared back to inheriting rather than pinned to whatever it inherited.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "types.ts"))]
#[serde(rename_all = "camelCase")]
pub struct SigningOverrides {
    pub format: Option<SigningFormat>,
    pub program: Option<String>,
    pub key: Option<String>,
    pub sign_commits: Option<bool>,
    pub sign_tags: Option<bool>,
}

impl SigningOverrides {
    /// True when this repository overrides nothing and simply inherits.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.format.is_none()
            && self.program.is_none()
            && self.key.is_none()
            && self.sign_commits.is_none()
            && self.sign_tags.is_none()
    }
}

/// The program each format signs with at one level, empty for git's default.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "types.ts"))]
pub struct SigningPrograms {
    pub openpgp: String,
    pub x509: String,
    pub ssh: String,
}

/// Signing as it stands for one repository: what will happen, what it inherits, what it sets.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "types.ts"))]
#[serde(rename_all = "camelCase")]
pub struct SigningScopes {
    /// What git will actually do here.
    pub effective: SigningConfig,
    /// The app-level defaults, which every repository inherits until it says otherwise.
    pub global: SigningConfig,
    /// What this repository sets for itself.
    pub local: SigningOverrides,
    /// Each format's program as git runs it here: git keeps one per format, and a form switched
    /// to another shows that format's own.
    pub effective_programs: SigningPrograms,
    /// Each format's program at the app level.
    pub global_programs: SigningPrograms,
}

impl RepoLocation {
    /// Reads signing at every level.
    ///
    /// A key belongs to a repository, not to a person: the same user signs work commits with a
    /// company key and their own with another. So the app-level setting is a default and the
    /// repository overrides it, which is exactly how git's own configuration is layered —
    /// using it rather than a private store means the command line agrees with Coral.
    ///
    /// # Errors
    /// Propagates git failures other than the absent key `git config` reports with exit 1.
    pub async fn signing_scopes(
        &self,
        runner: &GitRunner,
        app: AppConfig<'_>,
    ) -> Result<SigningScopes, CoralError> {
        let effective = self.read_signing(runner, Scope::Effective(app)).await?;
        let global = self.read_signing(runner, Scope::App(app)).await?;

        let local = SigningOverrides {
            format: self
                .config_get(runner, Scope::Repository, "gpg.format")
                .await?
                .map(|v| SigningFormat::parse(&v)),
            program: self
                .program_in(runner, Scope::Repository, effective.format)
                .await?,
            key: self
                .config_get(runner, Scope::Repository, "user.signingkey")
                .await?,
            sign_commits: self
                .config_get(runner, Scope::Repository, "commit.gpgsign")
                .await?
                .map(|v| crate::config::truthy(&v)),
            sign_tags: self
                .config_get(runner, Scope::Repository, "tag.gpgSign")
                .await?
                .map(|v| crate::config::truthy(&v)),
        };

        Ok(SigningScopes {
            effective,
            global,
            local,
            effective_programs: self.programs_in(runner, Scope::Effective(app)).await?,
            global_programs: self.programs_in(runner, Scope::App(app)).await?,
        })
    }

    /// Sets the app-level defaults every repository inherits.
    ///
    /// # Errors
    /// Propagates git failures.
    pub async fn set_signing_global(
        &self,
        runner: &GitRunner,
        app: AppConfig<'_>,
        config: &SigningConfig,
    ) -> Result<(), CoralError> {
        let at = Scope::App(app);
        let program = self.program_key(runner, at, config.format).await?;
        self.save_signing(runner, at, &app_entries(config, &program), None)
            .await
    }

    /// Saves a form of the app-level settings: only what `edited` changes from `read`, what
    /// the form was filled from. A setting changed elsewhere since is left as it now is, and a
    /// program left as read is no change, whatever the format: it was read under the old one.
    ///
    /// # Errors
    /// Propagates git failures.
    pub async fn edit_signing_global(
        &self,
        runner: &GitRunner,
        app: AppConfig<'_>,
        read: &SigningConfig,
        edited: &SigningConfig,
    ) -> Result<(), CoralError> {
        let at = Scope::App(app);
        let was = self.program_key(runner, at, read.format).await?;
        let program = if edited.program == read.program {
            was.clone()
        } else {
            self.program_key(runner, at, edited.format).await?
        };
        let read = app_entries(read, &was);
        self.save_signing(runner, at, &app_entries(edited, &program), Some(&read))
            .await
    }

    /// Sets what this repository overrides. A `None` field clears the override.
    ///
    /// `format` says which program key the override applies to, since git stores the program
    /// per format rather than once.
    ///
    /// # Errors
    /// Propagates git failures.
    pub async fn set_signing_local(
        &self,
        runner: &GitRunner,
        overrides: &SigningOverrides,
        format: SigningFormat,
    ) -> Result<(), CoralError> {
        let program = self.program_key(runner, Scope::Repository, format).await?;
        let mut entries = local_entries(overrides, &program);
        if overrides.is_empty() {
            let named: Vec<String> = entries.iter().map(|(key, _)| key.clone()).collect();
            let others = self.programs_set_here(runner, &named).await?;
            entries.extend(others.into_iter().map(|key| (key, None)));
            // Only what the repository's own file sets: signing turned on by a file it includes
            // is that file's, and asking to clear it refused the whole of following the app.
            let mut own = Vec::with_capacity(entries.len());
            for entry in entries {
                if self
                    .config_sets(runner, Scope::Repository, &entry.0)
                    .await?
                {
                    own.push(entry);
                }
            }
            // The working tree's own `config.worktree` is one of them, read as unset by the
            // file a save writes: dropped from the save as unchanged, git went on reading it.
            let cleared: Vec<(&str, bool)> =
                own.iter().map(|(key, _)| (key.as_str(), true)).collect();
            self.config_writable(runner, Scope::Repository, &cleared)
                .await?;
            entries = own;
        }
        self.save_signing(runner, Scope::Repository, &entries, None)
            .await
    }

    // Following the app level again drops every format's program the repository sets, not only
    // the one in effect: another's left behind came back with the next change of format. One a
    // file the repository includes sets is that file's, and asking to clear it refused the lot.
    async fn programs_set_here(
        &self,
        runner: &GitRunner,
        named: &[String],
    ) -> Result<Vec<String>, CoralError> {
        let mut set = Vec::new();
        for format in [
            SigningFormat::OpenPgp,
            SigningFormat::X509,
            SigningFormat::Ssh,
        ] {
            let key = self.program_key(runner, Scope::Repository, format).await?;
            let other = other_name(&key, None).map(|(other, _)| other);
            for key in std::iter::once(key).chain(other) {
                if !named.contains(&key)
                    && !set.contains(&key)
                    && self.config_sets(runner, Scope::Repository, &key).await?
                {
                    set.push(key);
                }
            }
        }
        Ok(set)
    }

    /// Refuses, writing nothing, what [`Self::edit_signing_local`] would refuse.
    ///
    /// # Errors
    /// [`CoralError::Refused`] as the save would be; otherwise git failures.
    pub async fn signing_local_writable(
        &self,
        runner: &GitRunner,
        read: &SigningOverrides,
        edited: &SigningOverrides,
        format: SigningFormat,
    ) -> Result<(), CoralError> {
        let (read, entries) = self.local_edit(runner, read, edited, format).await?;
        self.config_changes(runner, Scope::Repository, &changed(&entries, Some(&read)))
            .await
            .map(|_| ())
    }

    /// Saves a form of this repository's overrides, as [`Self::edit_signing_global`] does.
    ///
    /// # Errors
    /// Propagates git failures.
    pub async fn edit_signing_local(
        &self,
        runner: &GitRunner,
        read: &SigningOverrides,
        edited: &SigningOverrides,
        format: SigningFormat,
    ) -> Result<(), CoralError> {
        let (read, entries) = self.local_edit(runner, read, edited, format).await?;
        self.save_signing(runner, Scope::Repository, &entries, Some(&read))
            .await
    }

    // The entries of this repository's overrides as a form read them and as it sends them
    // back, a program left as read under the name it was read under.
    async fn local_edit<'a>(
        &self,
        runner: &GitRunner,
        read: &'a SigningOverrides,
        edited: &'a SigningOverrides,
        format: SigningFormat,
    ) -> Result<(Entries<'a>, Entries<'a>), CoralError> {
        self.refuse_another_format(runner, format).await?;
        let read_format = read.format.unwrap_or(format);
        let was = self
            .program_key(runner, Scope::Repository, read_format)
            .await?;
        let program = if edited.program == read.program {
            was.clone()
        } else {
            self.program_key(runner, Scope::Repository, format).await?
        };
        Ok((local_entries(read, &was), local_entries(edited, &program)))
    }

    // A form for another format than the working tree's own `config.worktree` sets, which git
    // reads over the repository's file: a key picked or generated in an OpenPGP form there was
    // saved as no change of format, and git handed it to ssh.
    async fn refuse_another_format(
        &self,
        runner: &GitRunner,
        format: SigningFormat,
    ) -> Result<(), CoralError> {
        if !self.config_worktree_sets(runner, "gpg.format").await? {
            return Ok(());
        }
        let set = self.config_get_here(runner, "gpg.format").await?;
        if set.is_none_or(|set| SigningFormat::parse(&set) == format) {
            return Ok(());
        }
        Err(CoralError::Refused {
            label: "save",
            detail: "gpg.format is set in this working tree's own config.worktree, which git \
                     reads over this repository's; change it there"
                .to_owned(),
        })
    }

    // With what a form read, only the settings it changes: it sends back every one it shows,
    // and one changed in a terminal since it was filled is the newer word on that setting.
    // The app level alone reads a key a conditional include sets as unset, and the `false`
    // sent back for it, written after the include, turned signing off everywhere it was for.
    async fn save_signing(
        &self,
        runner: &GitRunner,
        scope: Scope<'_>,
        entries: &[(String, Option<&str>)],
        read: Option<&[(String, Option<&str>)]>,
    ) -> Result<(), CoralError> {
        self.config_save(runner, scope, &changed(entries, read))
            .await
    }

    /// One configuration value as it applies here, or empty when unset.
    ///
    /// # Errors
    /// Propagates git failures other than the absent key.
    pub async fn config_value(&self, runner: &GitRunner, key: &str) -> Result<String, CoralError> {
        Ok(self
            .config_get(runner, Scope::Effective(AppConfig(None)), key)
            .await?
            .unwrap_or_default())
    }

    async fn read_signing(
        &self,
        runner: &GitRunner,
        scope: Scope<'_>,
    ) -> Result<SigningConfig, CoralError> {
        let format = SigningFormat::parse(
            &self
                .config_get(runner, scope, "gpg.format")
                .await?
                .unwrap_or_default(),
        );
        let program = self.program_in(runner, scope, format).await?;

        Ok(SigningConfig {
            format,
            program: program.unwrap_or_default(),
            key: self
                .config_get(runner, scope, "user.signingkey")
                .await?
                .unwrap_or_default(),
            sign_commits: self
                .config_get(runner, scope, "commit.gpgsign")
                .await?
                .is_some_and(|v| crate::config::truthy(&v)),
            sign_tags: self
                .config_get(runner, scope, "tag.gpgSign")
                .await?
                .is_some_and(|v| crate::config::truthy(&v)),
        })
    }
}

impl RepoLocation {
    // The program is kept per format: `gpg.ssh.program` is how ssh signing is pointed at a
    // different binary, and reading only `gpg.program` would report the wrong one. The openpgp
    // one under either name: a repository that set the older one read as setting none, and a
    // key generated there was made by another program than the one git signs with.
    async fn program_in(
        &self,
        runner: &GitRunner,
        scope: Scope<'_>,
        format: SigningFormat,
    ) -> Result<Option<String>, CoralError> {
        if format != SigningFormat::OpenPgp {
            let key = format!("gpg.{}.program", format.config_value());
            return self.config_get(runner, scope, &key).await;
        }
        Ok(self
            .config_last(runner, scope, OPENPGP_PROGRAM)
            .await?
            .map(|(_, program)| program))
    }

    async fn programs_in(
        &self,
        runner: &GitRunner,
        scope: Scope<'_>,
    ) -> Result<SigningPrograms, CoralError> {
        let of = async |format| {
            self.program_in(runner, scope, format)
                .await
                .map(Option::unwrap_or_default)
        };
        Ok(SigningPrograms {
            openpgp: of(SigningFormat::OpenPgp).await?,
            x509: of(SigningFormat::X509).await?,
            ssh: of(SigningFormat::Ssh).await?,
        })
    }

    // The name a level's program is written under: for openpgp, the one of its two git reads
    // there last, so a change is the one git reads.
    async fn program_key(
        &self,
        runner: &GitRunner,
        scope: Scope<'_>,
        format: SigningFormat,
    ) -> Result<String, CoralError> {
        if format == SigningFormat::OpenPgp
            && let Some((key, _)) = self.config_last(runner, scope, OPENPGP_PROGRAM).await?
        {
            return Ok(key);
        }
        Ok(format!("gpg.{}.program", format.config_value()))
    }
}

// Each setting with the value written for it, `None` to clear it.
type Entries<'a> = Vec<(String, Option<&'a str>)>;

// The entries that differ from what was read in the same place, or all of them, read nothing.
fn changed<'e>(
    entries: &'e [(String, Option<&'e str>)],
    read: Option<&[(String, Option<&str>)]>,
) -> Vec<(&'e str, Option<&'e str>)> {
    entries
        .iter()
        .enumerate()
        .filter(|(at, entry)| read.is_none_or(|read| read.get(*at) != Some(*entry)))
        .map(|(_, (key, value))| (key.as_str(), *value))
        .collect()
}

// The settings in the order both levels keep them, each under the key git reads: the program's
// is the format's own, so one read under another format is another setting.
fn app_entries<'a>(config: &'a SigningConfig, program: &str) -> Vec<(String, Option<&'a str>)> {
    let named = some_unless_empty(&config.program);
    let mut entries = vec![
        ("gpg.format".to_owned(), Some(config.format.config_value())),
        (program.to_owned(), named),
        ("user.signingkey".to_owned(), some_unless_empty(&config.key)),
        (
            "commit.gpgsign".to_owned(),
            Some(bool_str(config.sign_commits)),
        ),
        ("tag.gpgSign".to_owned(), Some(bool_str(config.sign_tags))),
    ];
    entries.extend(other_name(program, named));
    entries
}

// Cleared, an openpgp program goes under its other name too, or that is the one git runs. Told
// by the name rather than the format, which a program left as read under another does not have.
fn other_name<'a>(program: &str, named: Option<&str>) -> Option<(String, Option<&'a str>)> {
    let other = match program {
        "gpg.program" => "gpg.openpgp.program",
        "gpg.openpgp.program" => "gpg.program",
        _ => return None,
    };
    named.is_none().then(|| (other.to_owned(), None))
}

fn local_entries<'a>(
    overrides: &'a SigningOverrides,
    program: &str,
) -> Vec<(String, Option<&'a str>)> {
    let named = overrides.program.as_deref().and_then(some_unless_empty);
    let mut entries = vec![
        (
            "gpg.format".to_owned(),
            overrides.format.map(SigningFormat::config_value),
        ),
        (program.to_owned(), named),
        (
            "user.signingkey".to_owned(),
            overrides.key.as_deref().and_then(some_unless_empty),
        ),
        (
            "commit.gpgsign".to_owned(),
            overrides.sign_commits.map(bool_str),
        ),
        ("tag.gpgSign".to_owned(), overrides.sign_tags.map(bool_str)),
    ];
    entries.extend(other_name(program, named));
    entries
}

const fn bool_str(on: bool) -> &'static str {
    if on { "true" } else { "false" }
}

/// An override of nothing is no override, so the key is cleared rather than set to nothing.
///
/// git runs what `gpg.ssh.program` names without looking at it first, so an empty value is not
/// "use the default": it is a program whose name is the empty string, and every signed commit
/// then fails with `cannot run : No such file or directory`, a sentence naming nothing anyone
/// can act on. One was written into a global config this way and sat there breaking ssh
/// signing for every repository that asked for it.
fn some_unless_empty(value: &str) -> Option<&str> {
    if value.is_empty() { None } else { Some(value) }
}

/// Parses `--with-colons` output from gpg or gpgsm into the keys that can sign.
///
/// The format is documented in `GnuPG`'s DETAILS file and is stable, which is the whole reason
/// to ask for it rather than parse the human listing. A `sec` record opens a key; the `fpr`
/// and `uid` records that follow belong to it until the next `sec`.
///
/// Expired keys are kept rather than dropped: a key that has just expired is exactly the one a
/// person is looking for when they come to this screen, and hiding it makes the screen look
/// broken instead of explaining.
#[must_use]
pub fn parse_secret_keys(output: &[u8]) -> Vec<SigningKey> {
    let text = String::from_utf8_lossy(output);
    let mut keys: Vec<SigningKey> = Vec::new();
    let mut open: Option<(SigningKey, bool)> = None;

    for line in text.lines() {
        let f: Vec<&str> = line.split(':').collect();
        match f.first().copied() {
            Some("sec") => {
                if let Some((key, can_sign)) = open.take()
                    && can_sign
                {
                    keys.push(key);
                }
                let validity = f.get(1).copied().unwrap_or_default();
                // Revoked and disabled keys cannot sign at all, so they are not offered.
                if matches!(validity, "r" | "d") {
                    open = None;
                    continue;
                }
                let expires = f
                    .get(6)
                    .and_then(|v| v.parse::<i64>().ok())
                    .filter(|v| *v > 0);
                // Lowercase capabilities describe this key; `s` is signing.
                let can_sign = f.get(11).is_some_and(|c| c.contains('s'));
                open = Some((
                    SigningKey {
                        id: f.get(4).copied().unwrap_or_default().to_owned(),
                        label: String::new(),
                        expires,
                        expired: validity == "e",
                    },
                    can_sign,
                ));
            }
            // The fingerprint is what `user.signingkey` should hold: a key id is only its last
            // 16 hex digits and two keys can share one.
            Some("fpr") => {
                if let Some((key, _)) = open.as_mut()
                    && let Some(fpr) = f.get(9).filter(|v| !v.is_empty())
                {
                    (*fpr).clone_into(&mut key.id);
                }
            }
            Some("uid") => {
                if let Some((key, _)) = open.as_mut()
                    && key.label.is_empty()
                    && let Some(uid) = f.get(9).filter(|v| !v.is_empty())
                {
                    key.label = unescape_colons(uid);
                }
            }
            _ => {}
        }
    }
    if let Some((key, can_sign)) = open
        && can_sign
    {
        keys.push(key);
    }
    keys
}

/// `GnuPG` escapes a colon in a user id as `\x3a`, and a backslash as `\x5c`.
fn unescape_colons(raw: &str) -> String {
    if !raw.contains("\\x") {
        return raw.to_owned();
    }
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let rest: String = chars.clone().take(3).collect();
        if let Some(hex) = rest.strip_prefix('x')
            && let Ok(byte) = u8::from_str_radix(hex, 16)
        {
            out.push(byte as char);
            chars.nth(2);
        } else {
            out.push(c);
        }
    }
    out
}

/// Lists the ssh public keys that could sign.
///
/// git's ssh signing takes a path to a public key, or the key itself, so these are listed by
/// file rather than asked of an agent — an agent-held key still needs a file for git to name.
#[must_use]
pub fn ssh_keys_in(dir: &Path) -> Vec<SigningKey> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut keys: Vec<SigningKey> = entries
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().is_some_and(|x| x == "pub"))
        .filter_map(|e| {
            let contents = std::fs::read_to_string(e.path()).ok()?;
            // `<type> <base64> <comment>`; the comment is what identifies it to a person.
            let mut parts = contents.split_whitespace();
            let kind = parts.next()?;
            parts.next()?;
            let comment = parts.next().unwrap_or("");
            Some(SigningKey {
                id: e.path().to_string_lossy().into_owned(),
                label: if comment.is_empty() {
                    kind.to_owned()
                } else {
                    format!("{comment} ({kind})")
                },
                expires: None,
                expired: false,
            })
        })
        .collect();
    keys.sort_by(|a, b| a.id.cmp(&b.id));
    keys
}

/// Runs a signing program and returns its stdout. `doing` names, as "cannot ...", what is
/// refused when it fails.
///
/// Not [`GitCommand`], which exists to run git and adds git's own arguments to everything. The
/// passphrase goes on stdin: an argument is visible in `ps` to every process on the machine
/// for as long as the program runs.
async fn run(
    doing: &'static str,
    program: &str,
    args: &[&str],
    stdin: Option<&SecretString>,
) -> Result<Vec<u8>, CoralError> {
    use tokio::io::AsyncWriteExt as _;

    // Built as a std command so it can be hidden the same way every git child is, then handed
    // to tokio: on Windows a console subsystem child opens a window whether or not it writes.
    let mut built = std::process::Command::new(program);
    built
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    crate::process::hide_console(&mut built);
    let mut command = tokio::process::Command::from(built);

    // A program that is not there is the settings' word, not git saying something unreadable.
    let mut child = command.spawn().map_err(|e| CoralError::Refused {
        label: doing,
        detail: format!("{program} could not be started: {e}"),
    })?;

    if let Some(mut pipe) = child.stdin.take() {
        let secret = stdin
            .map(|s| s.expose_secret().to_owned())
            .unwrap_or_default();
        let _ = pipe.write_all(secret.as_bytes()).await;
        let _ = pipe.shutdown().await;
    }

    let out = child
        .wait_with_output()
        .await
        .map_err(|e| CoralError::Refused {
            label: doing,
            detail: format!("{program} failed: {e}"),
        })?;

    if out.status.success() {
        return Ok(out.stdout);
    }
    Err(CoralError::Refused {
        label: doing,
        detail: String::from_utf8_lossy(&out.stderr).trim().to_owned(),
    })
}

/// Lists the keys available for a format.
///
/// # Errors
/// [`CoralError::Refused`] when the program is missing or refuses.
pub async fn list_keys(
    format: SigningFormat,
    program: &str,
) -> Result<Vec<SigningKey>, CoralError> {
    let program = if program.is_empty() {
        format.default_program()
    } else {
        program
    };

    match format {
        SigningFormat::Ssh => Ok(ssh_keys_in(&crate::ssh::default_directory())),
        SigningFormat::OpenPgp | SigningFormat::X509 => {
            let out = run(
                "list signing keys",
                program,
                &["--list-secret-keys", "--with-colons"],
                None,
            )
            .await?;
            Ok(parse_secret_keys(&out))
        }
    }
}

/// Creates a signing key and returns it.
///
/// 4096-bit RSA expiring in two years, which is what the reference offers. The passphrase may
/// be empty, meaning an unprotected key; that is the user's decision to make and gpg's own
/// default when it is not asked.
///
/// # Errors
/// [`CoralError::Refused`] with gpg's own message, which is worth showing: it explains a
/// missing agent or a rejected passphrase far better than anything invented here.
pub async fn generate_key(
    program: &str,
    name: &str,
    email: &str,
    passphrase: &SecretString,
) -> Result<SigningKey, CoralError> {
    if name.trim().is_empty() || email.trim().is_empty() {
        return Err(CoralError::Refused {
            label: "generate a signing key",
            detail: "a key needs a name and an email address; set user.name and user.email"
                .to_owned(),
        });
    }
    let program = if program.is_empty() { "gpg" } else { program };
    let uid = format!("{} <{}>", name.trim(), email.trim());

    // `loopback` tells gpg to take the passphrase from us rather than open a pinentry window
    // there is nobody to answer, and `--passphrase-fd 0` keeps it off the command line.
    let args = [
        "--batch",
        "--pinentry-mode",
        "loopback",
        "--passphrase-fd",
        "0",
        "--quick-generate-key",
        &uid,
        "rsa4096",
        "sign",
        "2y",
    ];
    run("generate a signing key", program, &args, Some(passphrase)).await?;

    let keys = list_keys(SigningFormat::OpenPgp, program).await?;
    keys.into_iter()
        .find(|k| k.label == uid)
        .ok_or_else(|| CoralError::Protocol {
            label: "signing",
            detail: "the key was created but could not be found afterwards".to_owned(),
        })
}
