//! What ssh did, read back from its own `-v` log.
//!
//! Which key git signs in with is ssh's decision, made out of the agent, `~/.ssh/config`, `-i`
//! and the default file names, and nothing git prints says which it was. ssh says, at `-v`:
//! each key it puts to the server, the one the server accepts, and whether a session followed.
//! The lines read here are OpenSSH's own, unchanged in substance from 7.4 to 10.2; the key
//! description moved its fingerprint from the front to the back in 8.0, and both are read.

/// One key as ssh names it.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "types.ts"))]
#[serde(rename_all = "camelCase")]
pub struct OfferedKey {
    /// The file ssh read it from, or the comment the agent holds it under.
    pub name: String,
    /// `ED25519`, `RSA`, `ECDSA`…, empty for a file ssh tried without its public half.
    pub kind: String,
    /// `SHA256:…`, empty for the same reason.
    pub fingerprint: String,
    /// Held by the agent rather than read from a file.
    pub agent: bool,
    /// Held on a PKCS#11 token, which may wait for its PIN or a touch before it signs.
    pub token: bool,
}

/// How one connection ended, as far as keys are concerned.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "types.ts"))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SshOutcome {
    /// Signed in with this key.
    SignedIn { key: OfferedKey },
    /// Signed in, but not with a key: a password, or a prompt answered.
    SignedInWithout { method: String },
    /// The server refused every key put to it, or there was none to put.
    Refused,
    /// The server would take this key and ssh could not sign with it: the agent declined, or
    /// the file needs a passphrase nobody was there to type.
    CouldNotSign { key: OfferedKey },
    /// Rode on a connection already open (`ControlMaster`), which offers no key at all.
    Reused,
    /// Never reached the point of offering one. `reason` is ssh's own line, when it gave one.
    NoAnswer { reason: Option<String> },
    /// Put this key to the server and ended before it answered: ssh was stopped part way.
    Unanswered { key: OfferedKey },
    /// The server would take this key, and ssh was still signing with it when it was
    /// stopped: a security key waiting for a touch, or an agent asking to confirm.
    StillSigning { key: OfferedKey },
}

/// One ssh connection, from its own log.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "types.ts"))]
#[serde(rename_all = "camelCase")]
pub struct SshConnection {
    /// The host as ssh connected to it, after any alias was resolved.
    pub host: String,
    pub port: Option<u16>,
    pub user: Option<String>,
    /// What the connection was for: `git-upload-pack '/group/project.git'`.
    pub command: Option<String>,
    /// Where it forwarded to, when it was the ssh a `ProxyJump` started on the way.
    pub jump_to: Option<String>,
    /// Every key put to the server, in the order ssh offered them.
    pub offered: Vec<OfferedKey>,
    pub outcome: SshOutcome,
}

/// Every connection in a log `ssh -v -E` wrote, in order.
///
/// A file can hold more than one: `-E` appends, and a connection starts at the version line
/// every `-v` run begins with.
#[must_use]
pub fn parse(log: &str) -> Vec<SshConnection> {
    let mut done = Vec::new();
    let mut open: Option<Reading> = None;
    for raw in log.lines() {
        let line = message(raw);
        if line.starts_with("OpenSSH_") {
            done.extend(open.take().map(Reading::finish));
            open = Some(Reading::default());
            continue;
        }
        open.get_or_insert_with(Reading::default).read(line, raw);
    }
    done.extend(open.map(Reading::finish));
    done
}

/// Whether ssh's last word in `log` is the server taking a key: still signing with it, as a
/// security key waiting for a touch is, not failed at it or gone on to anything else.
pub(crate) fn signing_at_the_end(log: &str) -> bool {
    const PAST: [&str; 5] = [
        "Next authentication method: ",
        "Offering public key: ",
        "Trying private key: ",
        "Authenticated to ",
        "OpenSSH_",
    ];
    let mut signing = false;
    for raw in log.lines() {
        let line = message(raw);
        if line.starts_with("Server accepts key: ") {
            signing = true;
        } else if line.contains("signing failed") || PAST.iter().any(|p| line.starts_with(p)) {
            signing = false;
        }
    }
    signing
}

/// A line without the `debugN: ` ssh puts in front of everything it says at `-v` and above.
fn message(raw: &str) -> &str {
    let line = raw.trim_end_matches('\r');
    match line.strip_prefix("debug") {
        Some(rest) if rest.starts_with(|c: char| c.is_ascii_digit()) => {
            rest.split_once(": ").map_or(line, |(_, said)| said)
        }
        _ => line,
    }
}

// How ssh said the server ended the sign-in, if it said.
#[derive(Default, PartialEq, Eq)]
enum Ending {
    #[default]
    Unsaid,
    // Hung up, as a server does after too many keys, without ssh saying "Permission denied".
    HungUp,
    Refused,
}

#[derive(Default)]
struct Reading {
    host: String,
    port: Option<u16>,
    user: Option<String>,
    command: Option<String>,
    jump_to: Option<String>,
    offered: Vec<OfferedKey>,
    /// The last key the server said it would take.
    accepted: Option<OfferedKey>,
    /// The key the last offer, try or acceptance was about: the one a session that follows
    /// was opened with. A file ssh reads whole is signed with at once, with no acceptance
    /// logged first, so the last acceptance is not always it.
    last: Option<OfferedKey>,
    signed_with: Option<OfferedKey>,
    // The server said what it made of the last key offered, taking it or listing what else it
    // would take.
    answered: bool,
    method: Option<String>,
    connected: bool,
    multiplexed: bool,
    ending: Ending,
    reason: Option<String>,
}

impl Reading {
    fn read(&mut self, line: &str, raw: &str) {
        if let Some(rest) = line.strip_prefix("Connecting to ") {
            self.connected = true;
            self.connecting(rest);
        } else if let Some(rest) = line.strip_prefix("Authenticating to ") {
            let (place, who) = rest.rsplit_once(" as ").unwrap_or((rest, ""));
            self.user = Some(who.trim_matches('\'').to_owned()).filter(|u| !u.is_empty());
            // Through a proxy there is no "Connecting to": this is the only line naming the host.
            if self.host.is_empty() {
                let (host, port) = place.rsplit_once(':').unwrap_or((place, ""));
                host.clone_into(&mut self.host);
                self.port = port.parse().ok();
            }
        } else if let Some(rest) = line.strip_prefix("channel_connect_stdio_fwd: ") {
            self.jump_to = Some(rest.trim().to_owned());
        } else if let Some(rest) = line.strip_prefix("Offering public key: ") {
            self.offer(described(rest));
        } else if let Some(rest) = line.strip_prefix("Trying private key: ") {
            // A file with no `.pub` beside it, read whole. ssh says this before it knows the
            // file is there at all, so it is a key that may have been put to the server.
            self.offer(OfferedKey {
                name: rest.trim().to_owned(),
                ..OfferedKey::default()
            });
        } else if let Some(rest) = line.strip_prefix("Server accepts key: ") {
            let named = described(rest);
            // Before 8.0 this line named the algorithm, not the key; it is the last one offered.
            let key = if named.fingerprint.is_empty() {
                self.offered.last().cloned()
            } else {
                Some(named)
            };
            self.accepted.clone_from(&key);
            self.last = key;
            self.answered = true;
        } else if line.starts_with("Authentications that can continue: ") {
            // After an offer, the server turning that key down: ssh may go on to a password
            // and wait at its prompt, which is not a key left unanswered.
            self.answered = true;
        } else if let Some(rest) = line.strip_prefix("Authenticated to ") {
            // Before 8.0 this line named no method; "Authentication succeeded" had already.
            if let Some(method) = rest.split('"').nth(1) {
                self.signed_in(method);
            }
        } else if let Some(rest) = line.strip_prefix("Authentication succeeded (") {
            self.signed_in(rest.split(')').next().unwrap_or_default());
        } else if let Some(rest) = line.strip_prefix("Sending command: ") {
            self.command = Some(rest.trim().to_owned());
        } else if line.starts_with("auto-mux: Trying existing master")
            || line.starts_with("mux_client_request_session")
        {
            self.multiplexed = true;
        } else if line.contains("Permission denied (") {
            self.ending = Ending::Refused;
        } else if line.starts_with("Received disconnect from ")
            || line.starts_with("Disconnected from ")
        {
            if self.ending == Ending::Unsaid {
                self.ending = Ending::HungUp;
            }
        } else if !raw.starts_with("debug") && failure(line) {
            self.reason = Some(line.trim().to_owned());
        }
    }

    fn signed_in(&mut self, method: &str) {
        self.method = Some(method.to_owned());
        self.signed_with = self.last.clone();
    }

    fn offer(&mut self, key: OfferedKey) {
        self.answered = false;
        self.last = Some(key.clone());
        self.offered.push(key);
    }

    /// `HOST [ADDRESS] port PORT.`
    fn connecting(&mut self, rest: &str) {
        let rest = rest.trim_end_matches('.');
        let (place, port) = rest.rsplit_once(" port ").unwrap_or((rest, ""));
        place
            .split(" [")
            .next()
            .unwrap_or(place)
            .clone_into(&mut self.host);
        self.port = port.trim().parse().ok();
    }

    fn finish(self) -> SshConnection {
        let outcome = match (&self.method, self.accepted) {
            (Some(method), _) if method == "publickey" => SshOutcome::SignedIn {
                key: self.signed_with.unwrap_or_default(),
            },
            (Some(method), _) => SshOutcome::SignedInWithout {
                method: method.clone(),
            },
            (None, Some(key)) => SshOutcome::CouldNotSign { key },
            (None, None) if self.multiplexed && !self.connected => SshOutcome::Reused,
            (None, None) if self.ending == Ending::Refused => SshOutcome::Refused,
            // A server that hangs up on too many keys has refused them without ssh saying so.
            // A log that just stops, with no word of how it ended, is ssh stopped part way.
            (None, None)
                if self.ending == Ending::Unsaid
                    && self.reason.is_none()
                    && !self.answered
                    && !self.offered.is_empty() =>
            {
                SshOutcome::Unanswered {
                    key: self.offered.last().cloned().unwrap_or_default(),
                }
            }
            (None, None) if !self.offered.is_empty() => SshOutcome::Refused,
            (None, None) => SshOutcome::NoAnswer {
                reason: self.reason,
            },
        };
        SshConnection {
            host: self.host,
            port: self.port,
            user: self.user,
            command: self.command,
            jump_to: self.jump_to,
            offered: self.offered,
            outcome,
        }
    }
}

/// Whether a line ssh prints at its default level says why it got no further.
fn failure(line: &str) -> bool {
    const SAID: [&str; 6] = [
        "ssh: ",
        "Host key verification failed",
        "kex_exchange_identification",
        "Connection closed by",
        "Connection timed out",
        "Connection reset by",
    ];
    SAID.iter().any(|said| line.starts_with(said))
}

/// A key as ssh describes it, read from the right so a path with spaces in it survives.
///
/// 8.0 and later: `/home/me/.ssh/id_ed25519 ED25519 SHA256:… explicit agent`. Before that:
/// `ED25519 SHA256:… /home/me/.ssh/id_ed25519`. A file ssh has no public half for is the
/// path alone.
fn described(text: &str) -> OfferedKey {
    let text = text.trim();
    let Some(at) = text.rfind(" SHA256:").or_else(|| text.rfind(" MD5:")) else {
        return OfferedKey {
            name: text.to_owned(),
            ..OfferedKey::default()
        };
    };
    let (front, back) = (&text[..at], text[at + 1..].trim());
    let (fingerprint, after) = back.split_once(' ').unwrap_or((back, ""));
    let flags = ["explicit", "agent", "token", "cert", "authenticator"];
    let mut agent = false;
    let mut token = false;
    let mut trailing_name = Vec::new();
    for word in after.split(' ').filter(|w| !w.is_empty()) {
        match word {
            "agent" => agent = true,
            "token" => token = true,
            w if flags.contains(&w) => {}
            w => trailing_name.push(w),
        }
    }
    let (name, kind) = if trailing_name.is_empty() {
        let (name, kind) = front.rsplit_once(' ').unwrap_or(("", front));
        (name.to_owned(), kind.to_owned())
    } else {
        // The order before 8.0: the kind first, the name after the fingerprint.
        (trailing_name.join(" "), front.to_owned())
    };
    OfferedKey {
        name,
        kind,
        fingerprint: fingerprint.to_owned(),
        agent,
        token,
    }
}

impl std::fmt::Display for OfferedKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let from = if self.agent { " from the agent" } else { "" };
        if self.fingerprint.is_empty() {
            write!(f, "{}{from}", self.name)
        } else {
            write!(
                f,
                "{}{from} ({} {})",
                self.name, self.kind, self.fingerprint
            )
        }
    }
}

impl SshConnection {
    /// One line for the activity log: who, which keys, and how it ended.
    #[must_use]
    pub fn summary(&self) -> String {
        let mut who = self.host.clone();
        if let Some(user) = &self.user {
            who = format!("{user}@{who}");
        }
        if let Some(port) = self.port.filter(|p| *p != 22) {
            who = format!("{who}:{port}");
        }
        let what = match (&self.command, &self.jump_to) {
            (Some(command), _) => format!(" for {command}"),
            (None, Some(to)) => format!(" as the jump to {to}"),
            (None, None) => String::new(),
        };
        let offered = if self.offered.is_empty() {
            String::new()
        } else {
            let keys: Vec<String> = self.offered.iter().map(ToString::to_string).collect();
            format!(" offered {};", keys.join(", then "))
        };
        // A pinned key is usually the only one offered, and its path is long: said once.
        let named = |key: &OfferedKey| {
            if self.offered.len() == 1 && self.offered[0] == *key {
                "it".to_owned()
            } else {
                key.name.clone()
            }
        };
        let ended = match &self.outcome {
            SshOutcome::SignedIn { key } => format!("signed in with {}", named(key)),
            SshOutcome::SignedInWithout { method } => {
                format!("signed in by {method}, not with a key")
            }
            SshOutcome::Refused if self.offered.is_empty() => {
                "there was no key to offer".to_owned()
            }
            SshOutcome::Refused => "the server refused every key".to_owned(),
            SshOutcome::CouldNotSign { key } => format!(
                "the server would take {}, but ssh could not sign with it: the agent refused, \
                 or the key needs its passphrase",
                named(key)
            ),
            SshOutcome::StillSigning { key } => format!(
                "the server would take {}, and ssh was still signing with it when stopped",
                named(key)
            ),
            SshOutcome::Reused => {
                "reused a connection already open, so no key was offered".to_owned()
            }
            SshOutcome::NoAnswer { reason: Some(why) } => format!("no answer: {why}"),
            SshOutcome::NoAnswer { reason: None } => "no answer".to_owned(),
            SshOutcome::Unanswered { key } => {
                format!(
                    "offered {}, and ended before the server answered",
                    named(key)
                )
            }
        };
        let to = if who.is_empty() {
            String::new()
        } else {
            format!(" {who}")
        };
        format!("ssh{to}{what}:{offered} {ended}.")
    }
}
