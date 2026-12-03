//! A stand-in for `ssh` that records which keys the real one offered.
//!
//! git, git-lfs and a `ProxyJump` all find ssh on `PATH`, whether git runs it on its own, as
//! `core.sshCommand` names it or as `GIT_SSH_COMMAND` does. So a directory holding a link
//! named `ssh` to Coral itself, put first on `PATH` for one action's git, is in the way of
//! every connection that action makes, and changes nothing about which key any of them uses:
//! the link runs the real ssh with the same arguments, adding only `-o LogLevel=DEBUG1 -E
//! <file>` in front, so ssh writes its own account of the connection where Coral can read it.
//! Setting `GIT_SSH_COMMAND` instead would have overridden a submodule's own key, and asking
//! git to trace would not have said which key ssh offered.
//!
//! The level as an option rather than `-v`, which logs the same lines: ssh hands its `-v`s on
//! to the ssh it starts for a `ProxyJump`, by the name it was started with, and a wrapper that
//! runs ssh by its path has that ssh print them into git's output. The price: a wrapper that
//! puts a `LogLevel` of its own before Coral's options wins, as ssh takes the first, and that
//! connection is not seen.
//!
//! `-E` rather than a pipe: everything ssh logs goes to the file, which the relay follows,
//! writing back to stderr as they come the lines ssh would have shown at the level it was
//! asked for. And a `ControlPersist` master keeps no pipe of git's open behind it, which is
//! what hangs a fetch.
//!
//! Not below INFO. ssh prints a server's banner straight to stderr from INFO up, and its log
//! marks an error no differently from an INFO line, so at `LogLevel ERROR` or quieter the
//! relay could not keep git's errors as they were: it hands ssh over untouched, and leaves a
//! mark saying why nothing was logged. Knowing the level costs an `ssh -G`, which runs a
//! `Match exec` a second time.
//!
//! Unix only. Git for Windows puts its own `usr/bin` before anything on `PATH`, so a link
//! there would never be reached; the window says which key is configured instead.

use std::ffi::{OsStr, OsString};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::sshlog::SshConnection;

/// Where a relayed ssh writes its log: the trail of the action it belongs to.
pub const TRAIL_VAR: &str = "CORAL_SSH_TRAIL";
/// How many relays deep this is, a last stop for a loop nothing else caught.
const DEPTH_VAR: &str = "CORAL_SSH_DEPTH";
/// The programs relays have handed this ssh to, in order.
const PASSED_VAR: &str = "CORAL_SSH_PASSED";
/// ssh's own number for INFO, below which the relay stands aside.
const INFO: u8 = 3;

/// What git runs on the far side. Nothing else is watched: a hook that runs ssh, or a tool of
/// the user's, gets the real ssh untouched.
const TRANSPORTS: [&str; 5] = [
    "git-upload-pack",
    "git-receive-pack",
    "git-upload-archive",
    "git-lfs-authenticate",
    "git-lfs-transfer",
];

static BINARY: OnceLock<PathBuf> = OnceLock::new();

/// Names the program the link in each trail points at: the one running, so the relay is the
/// same build as the window that reads its logs.
pub fn configure(binary: PathBuf) {
    let _ = BINARY.set(binary);
}

/// Whether this process was started as `ssh`, through the link a trail holds.
#[must_use]
pub fn invoked_as_ssh(argv0: &OsStr) -> bool {
    Path::new(argv0)
        .file_stem()
        .is_some_and(|stem| stem == "ssh")
}

/// Where one action's ssh logs go, with the link that sends its ssh there. Both are removed
/// with it, so nothing is left behind in the temporary directory when the action is over.
#[derive(Debug)]
pub struct SshTrail {
    dir: tempfile::TempDir,
    relayed: bool,
}

impl SshTrail {
    /// A private directory, readable by this user alone, holding `bin/ssh` when there is a
    /// program to link it to.
    ///
    /// # Errors
    /// The directory could not be made.
    pub fn new() -> std::io::Result<Self> {
        let dir = tempfile::Builder::new().prefix("coral-ssh-").tempdir()?;
        let relayed = BINARY
            .get()
            .is_some_and(|binary| link(binary, dir.path()).is_ok());
        Ok(Self { dir, relayed })
    }

    /// Whether git's ssh will pass through the link. Not on Windows, and not when the link
    /// could not be made; the caller then says which key is configured instead.
    #[must_use]
    pub fn relayed(&self) -> bool {
        self.relayed
    }

    /// The environment that sends a command's ssh through the link.
    pub(crate) fn env(&self) -> Vec<(&'static str, OsString)> {
        if !self.relayed {
            return Vec::new();
        }
        let mut paths = vec![self.dir.path().join("bin")];
        if let Some(path) = std::env::var_os("PATH") {
            paths.extend(std::env::split_paths(&path));
        }
        let Ok(joined) = std::env::join_paths(paths) else {
            return Vec::new();
        };
        vec![
            ("PATH", joined),
            (TRAIL_VAR, self.dir.path().as_os_str().to_owned()),
        ]
    }

    /// Every connection logged so far, in the order they were opened.
    ///
    /// Read after the action rather than reported by the relay as it goes, so a connection
    /// the action's cancel killed outright still says how far it got.
    #[must_use]
    pub fn connections(&self) -> Vec<SshConnection> {
        let Ok(entries) = std::fs::read_dir(self.dir.path()) else {
            return Vec::new();
        };
        let mut logs: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "log"))
            .collect();
        // Named for the moment each started, so the names sort in the order they did.
        logs.sort();
        logs.iter()
            .filter_map(|p| std::fs::read(p).ok())
            .flat_map(|bytes| crate::sshlog::parse(&String::from_utf8_lossy(&bytes)))
            .collect()
    }

    /// Whether ssh ran asked to log below INFO, which the relay leaves alone.
    #[must_use]
    pub fn quiet(&self) -> bool {
        std::fs::read_dir(self.dir.path()).is_ok_and(|entries| {
            entries
                .flatten()
                .any(|e| e.path().extension().is_some_and(|x| x == "quiet"))
        })
    }
}

#[cfg(unix)]
fn link(binary: &Path, trail: &Path) -> std::io::Result<()> {
    let bin = trail.join("bin");
    std::fs::create_dir(&bin)?;
    std::os::unix::fs::symlink(binary, bin.join("ssh"))
}

/// See the module: there is nothing on Windows for the link to stand in front of.
#[cfg(not(unix))]
fn link(_: &Path, _: &Path) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

/// Runs the real ssh for whoever started this as `ssh`, and answers with its exit code.
#[must_use]
pub fn run(args: &[OsString]) -> i32 {
    let depth: u32 = std::env::var(DEPTH_VAR)
        .ok()
        .and_then(|d| d.parse().ok())
        .unwrap_or(0);
    if depth >= 8 {
        eprintln!("coral: the ssh on PATH runs ssh by name, which reaches Coral's relay again");
        return 255;
    }
    let trail = std::env::var_os(TRAIL_VAR).map(PathBuf::from);
    let mut passed = passed_on();
    // Reached again through a wrapper on PATH that a relay ran: the file it added is still in
    // the arguments. That wrapper has had its turn, so it is skipped, or each would hand ssh to
    // the other for ever. A jump is a fresh ssh, carries no such file, and skips nothing.
    if !trail.as_deref().is_some_and(|t| carries_mark(args, t)) {
        passed.clear();
    }
    let Some(program) = real_ssh(&passed) else {
        eprintln!("ssh: command not found");
        return 127;
    };
    passed.push(program.clone());
    let to = Ssh {
        program,
        depth,
        passed,
    };
    let read = Arguments::read(args);
    match trail.filter(|_| read.watched()) {
        Some(trail) => watched(&to, args, &trail, &read),
        None => handed_over(to.command().args(args)),
    }
}

/// The real ssh this relay hands to, and what the relays before it handed to.
struct Ssh {
    program: PathBuf,
    depth: u32,
    passed: Vec<PathBuf>,
}

impl Ssh {
    /// The real ssh, one relay deeper.
    fn command(&self) -> std::process::Command {
        let mut ssh = std::process::Command::new(&self.program);
        ssh.env(DEPTH_VAR, (self.depth + 1).to_string());
        if let Ok(passed) = std::env::join_paths(&self.passed) {
            ssh.env(PASSED_VAR, passed);
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt as _;
            // The name ssh gives itself to a `ProxyJump`, which then reaches the relay as well
            // and is logged rather than printing its `-v` lines into git's output.
            ssh.arg0("ssh");
        }
        ssh
    }
}

/// Runs ssh logging into the trail, writing back what it would have shown.
fn watched(to: &Ssh, args: &[OsString], trail: &Path, read: &Arguments) -> i32 {
    let level = resolved_level(to, args, trail).unwrap_or_else(|| read.level());
    if level < INFO {
        let _ = file_in(trail, "quiet");
        return handed_over(to.command().args(args));
    }
    let Some(log) = file_in(trail, "log") else {
        return handed_over(to.command().args(args));
    };
    let mut ssh = to.command();
    // First, where ssh lets an option win over the same one later and over its config.
    ssh.arg("-o")
        .arg("LogLevel=DEBUG1")
        .arg("-E")
        .arg(&log)
        .args(args);
    match ssh.spawn() {
        Ok(child) => followed(child, &log, level),
        Err(e) => {
            eprintln!("ssh: {e}");
            255
        }
    }
}

/// The level ssh logs at with these arguments, as ssh itself resolves it: from them, from
/// `~/.ssh/config`, and from whatever a wrapper on PATH adds. `ssh -G` prints the configuration
/// it would connect with and connects to nothing; the `-E` into the trail is the mark that
/// lets a wrapper's own `ssh` past it.
fn resolved_level(to: &Ssh, args: &[OsString], trail: &Path) -> Option<u8> {
    let mark = file_in(trail, "level")?;
    let out = to
        .command()
        .arg("-E")
        .arg(&mark)
        .arg("-G")
        .args(args)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .find_map(|line| level_named(line.strip_prefix("loglevel ")?.trim()))
}

/// The programs relays before this one handed to.
fn passed_on() -> Vec<PathBuf> {
    std::env::var_os(PASSED_VAR)
        .map(|v| std::env::split_paths(&v).collect())
        .unwrap_or_default()
}

/// Whether the arguments send ssh's log into the trail, which only a relay does.
fn carries_mark(args: &[OsString], trail: &Path) -> bool {
    args.windows(2)
        .any(|pair| pair[0] == "-E" && Path::new(&pair[1]).parent() == Some(trail))
}

/// Waits for ssh, writing back what it logs as it logs it.
///
/// As it goes rather than once ssh is done, so a warning about the host key still comes
/// before what the server itself sends to stderr, which ssh passes straight through.
fn followed(mut child: std::process::Child, log: &Path, level: u8) -> i32 {
    let mut replay = Replay::new(level);
    let mut file = std::fs::File::open(log).ok();
    loop {
        if let Some(file) = file.as_mut() {
            replay.read(file);
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                if let Some(file) = file.as_mut() {
                    replay.read(file);
                }
                replay.finish();
                return code(status);
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(10)),
            Err(e) => {
                replay.finish();
                eprintln!("ssh: {e}");
                return 255;
            }
        }
    }
}

/// The first `ssh` on `PATH` that is neither this program nor one of `skipped`.
fn real_ssh(skipped: &[PathBuf]) -> Option<PathBuf> {
    // Both sides resolved: macOS reports the link this was started through, Linux the target.
    let me = std::env::current_exe().and_then(std::fs::canonicalize).ok();
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(if cfg!(windows) { "ssh.exe" } else { "ssh" }))
        .filter(|candidate| runnable(candidate))
        .filter(|candidate| !skipped.contains(candidate))
        .find(|candidate| std::fs::canonicalize(candidate).ok() != me)
}

#[cfg(unix)]
fn runnable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn runnable(path: &Path) -> bool {
    path.is_file()
}

/// A file of this process's own in the trail, or `None` when it cannot be written, which
/// leaves the connection unwatched rather than failing it.
fn file_in(trail: &Path, kind: &str) -> Option<PathBuf> {
    let started = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let file = trail.join(format!("{started:020}-{}.{kind}", std::process::id()));
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&file)
        .ok()
        .map(|_| file)
}

/// Becomes the real ssh, unwatched.
#[cfg(unix)]
fn handed_over(ssh: &mut std::process::Command) -> i32 {
    use std::os::unix::process::CommandExt as _;
    let e = ssh.exec();
    eprintln!("ssh: {e}");
    255
}

#[cfg(not(unix))]
fn handed_over(ssh: &mut std::process::Command) -> i32 {
    match ssh.status() {
        Ok(status) => code(status),
        Err(e) => {
            eprintln!("ssh: {e}");
            255
        }
    }
}

/// The exit code a shell would report: ssh's own, or 128 and the signal that ended it.
fn code(status: std::process::ExitStatus) -> i32 {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt as _;
        if let Some(signal) = status.signal() {
            return 128 + signal;
        }
    }
    status.code().unwrap_or(255)
}

/// Writes back to stderr what ssh would have printed there at the level it was asked for.
struct Replay {
    level: u8,
    partial: Vec<u8>,
}

impl Replay {
    fn new(level: u8) -> Self {
        Self {
            level,
            partial: Vec::new(),
        }
    }

    /// Whatever ssh has added to its log since the last read, a whole line at a time.
    fn read(&mut self, file: &mut std::fs::File) {
        use std::io::Read as _;
        let _ = file.read_to_end(&mut self.partial);
        let Some(end) = self.partial.iter().rposition(|b| *b == b'\n') else {
            return;
        };
        let whole: Vec<u8> = self.partial.drain(..=end).collect();
        self.write(&whole);
    }

    fn finish(&mut self) {
        let rest = std::mem::take(&mut self.partial);
        self.write(&rest);
    }

    fn write(&self, bytes: &[u8]) {
        let text = String::from_utf8_lossy(bytes);
        let mut err = std::io::stderr().lock();
        for line in text.lines().filter(|line| shown(line, self.level)) {
            // ssh ends a line with CR LF on stderr, and with LF alone in the file `-E` names.
            let _ = write!(err, "{line}\r\n");
        }
    }
}

/// ssh's levels, as numbers: `QUIET` 0 to `DEBUG3` 7, `INFO` (3) by default.
fn level_named(name: &str) -> Option<u8> {
    let level = match name.to_ascii_uppercase().as_str() {
        "QUIET" => 0,
        "FATAL" => 1,
        "ERROR" => 2,
        "INFO" => 3,
        "VERBOSE" => 4,
        "DEBUG" | "DEBUG1" => 5,
        "DEBUG2" => 6,
        "DEBUG3" => 7,
        _ => return None,
    };
    Some(level)
}

/// Whether ssh, run at `level`, would have printed this line of its `-v` log.
///
/// Measured rather than read from the source: the same connections logged at `INFO` and at
/// `VERBOSE` differ by "Authenticated to", "Transferred:" and "Bytes per second:", and `INFO`
/// adds "Warning: Permanently added" over `ERROR`.
pub(crate) fn shown(line: &str, level: u8) -> bool {
    const VERBOSE: [&str; 3] = ["Authenticated to ", "Transferred: ", "Bytes per second: "];
    if let Some(rest) = line.strip_prefix("debug") {
        let n = rest
            .bytes()
            .next()
            .filter(u8::is_ascii_digit)
            .map(|b| b - b'0');
        if let Some(n) = n {
            return level >= 4 + n;
        }
    }
    if line.starts_with("OpenSSH_") {
        return level >= 5;
    }
    if VERBOSE.iter().any(|v| line.starts_with(v)) {
        return level >= 4;
    }
    if line.starts_with("Warning: Permanently added") {
        return level >= 3;
    }
    level >= 1
}

/// ssh's arguments, read as ssh reads them.
#[derive(Debug, Default)]
pub(crate) struct Arguments {
    flags: Vec<char>,
    options: Vec<String>,
    command: Vec<String>,
}

impl Arguments {
    /// The options ssh takes a value for, from `ssh(1)`.
    const VALUED: &'static str = "BbcDEeFIiJLlmOoPpQRSWw";

    pub(crate) fn read(args: &[OsString]) -> Self {
        let mut read = Self::default();
        let mut words = args.iter().map(|a| a.to_string_lossy().into_owned());
        let mut destination = false;
        while let Some(word) = words.next() {
            if word == "--" {
                // No options after it: the destination, if it has not come yet, then the
                // command.
                if !destination {
                    let _ = words.next();
                }
                read.command.extend(words.by_ref());
                break;
            }
            match word.strip_prefix('-').filter(|w| !w.is_empty()) {
                // ssh reads options after the destination too, as long as they come before
                // the command.
                Some(cluster) if read.command.is_empty() => read.cluster(cluster, &mut words),
                _ if !destination => destination = true,
                _ => read.command.push(word),
            }
        }
        read
    }

    /// `-vT`, `-p22`, `-o Name=value`: flags run together until one that takes a value.
    fn cluster(&mut self, cluster: &str, rest: &mut impl Iterator<Item = String>) {
        for (at, flag) in cluster.char_indices() {
            if Self::VALUED.contains(flag) {
                let inline = &cluster[at + flag.len_utf8()..];
                let value = if inline.is_empty() {
                    rest.next().unwrap_or_default()
                } else {
                    inline.to_owned()
                };
                if flag == 'o' {
                    self.options.push(value);
                }
                self.flags.push(flag);
                return;
            }
            self.flags.push(flag);
        }
    }

    /// Whether this is git's own transport, or a jump on the way to one, and nothing here
    /// already decides where ssh's log goes or what ssh is for.
    pub(crate) fn watched(&self) -> bool {
        const HANDS_OFF: [char; 6] = ['q', 'E', 'y', 'G', 'V', 'O'];
        if self.flags.iter().any(|f| HANDS_OFF.contains(f)) {
            return false;
        }
        if self.flags.contains(&'W') {
            return true;
        }
        let first = self.command.join(" ");
        let program = first.split_whitespace().next().unwrap_or_default();
        // By its name, whatever its directory: `remote.<name>.uploadpack` may give a path.
        let program = Path::new(program.trim_matches(['\'', '"']))
            .file_name()
            .and_then(OsStr::to_str)
            .unwrap_or_default();
        TRANSPORTS.contains(&program)
    }

    /// The level ssh was asked for on its command line, for when `ssh -G` cannot say.
    pub(crate) fn level(&self) -> u8 {
        let named = self.options.iter().rev().find_map(|o| {
            let (key, value) = o.split_once(['=', ' '])?;
            key.trim()
                .eq_ignore_ascii_case("LogLevel")
                .then(|| level_named(value.trim()))
                .flatten()
        });
        let verbose = self.flags.iter().filter(|f| **f == 'v').count();
        match (named, verbose) {
            (_, n) if n > 0 => u8::try_from(4 + n.min(3)).unwrap_or(7),
            (Some(level), _) => level,
            (None, _) => 3,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(words: &[&str]) -> Vec<OsString> {
        words.iter().map(OsString::from).collect()
    }

    #[test]
    fn git_fetching_over_its_own_ssh_is_watched() {
        let read = Arguments::read(&args(&[
            "-o",
            "SendEnv=GIT_PROTOCOL",
            "-p",
            "2222",
            "git@example.org",
            "git-upload-pack '/group/project.git'",
        ]));
        assert!(read.watched());
        assert_eq!(read.level(), 3);
    }

    #[test]
    fn coral_s_own_pin_in_front_of_git_s_arguments_is_watched() {
        let read = Arguments::read(&args(&[
            "-F",
            "none",
            "-i",
            "/home/me/.ssh/work key",
            "-o",
            "IdentitiesOnly=yes",
            "-o",
            "SendEnv=GIT_PROTOCOL",
            "git@example.org",
            "git-receive-pack 'group/project.git'",
        ]));
        assert!(read.watched());
    }

    #[test]
    fn anything_but_git_s_transport_is_left_alone() {
        // A hook, a deploy script, a terminal: none of them asked to be logged.
        assert!(!Arguments::read(&args(&["example.org", "uptime"])).watched());
        assert!(!Arguments::read(&args(&["-T", "git@github.com"])).watched());
    }

    #[test]
    fn a_transport_given_by_its_path_is_still_git_s() {
        // `remote.origin.uploadpack` set to a full path; found by review, logged nothing.
        let read = Arguments::read(&args(&[
            "git@example.org",
            "/usr/local/bin/git-upload-pack '/group/project.git'",
        ]));
        assert!(read.watched());
        assert!(!Arguments::read(&args(&["example.org", "/usr/bin/uptime"])).watched());
    }

    #[test]
    fn only_a_log_into_the_trail_marks_a_relay_s_own_arguments() {
        // Through a wrapper the relay ran, its `-E` is still there; a jump's ssh has none, and
        // a log of the user's own elsewhere is not the mark.
        let trail = Path::new("/tmp/coral-ssh-x");
        let ours = args(&[
            "-o",
            "LogLevel=DEBUG1",
            "-E",
            "/tmp/coral-ssh-x/1-2.log",
            "host",
        ]);
        assert!(carries_mark(&ours, trail));
        assert!(!carries_mark(&args(&["-W", "[h]:22", "jump"]), trail));
        assert!(!carries_mark(
            &args(&["-E", "/home/me/ssh.log", "host"]),
            trail
        ));
    }

    #[test]
    fn a_jump_on_the_way_is_watched() {
        let read = Arguments::read(&args(&["-v", "-W", "[%h]:%p", "jump.example.org"]));
        assert!(read.watched());
    }

    #[test]
    fn a_command_line_that_already_says_where_ssh_logs_is_left_alone() {
        for flag in ["-q", "-E/tmp/mine.log", "-y", "-G", "-V", "-Oexit"] {
            let read =
                Arguments::read(&args(&[flag, "git@example.org", "git-upload-pack 'p.git'"]));
            assert!(!read.watched(), "{flag}");
        }
        // Run together with other flags, as `-qT` is.
        assert!(
            !Arguments::read(&args(&[
                "-qT",
                "git@example.org",
                "git-upload-pack 'p.git'"
            ]))
            .watched()
        );
    }

    #[test]
    fn a_double_dash_ends_the_options_before_or_after_the_destination() {
        let before = Arguments::read(&args(&["-p", "22", "--", "h", "git-upload-pack 'p'"]));
        assert!(before.watched());
        let after = Arguments::read(&args(&["h", "--", "git-upload-pack 'p'"]));
        assert!(after.watched());
    }

    #[test]
    fn options_after_the_destination_are_still_options() {
        let read = Arguments::read(&args(&[
            "git@example.org",
            "-p",
            "2222",
            "git-upload-pack 'p.git'",
        ]));
        assert!(read.watched());
    }

    #[test]
    fn the_level_asked_for_decides_what_is_written_back() {
        let level = |words: &[&str]| Arguments::read(&args(words)).level();
        assert_eq!(
            level(&["-o", "LogLevel=ERROR", "h", "git-upload-pack 'p'"]),
            2
        );
        assert_eq!(level(&["-oLogLevel=quiet", "h", "git-upload-pack 'p'"]), 0);
        assert_eq!(level(&["-vv", "h", "git-upload-pack 'p'"]), 6);
        assert_eq!(level(&["h", "git-upload-pack 'p'"]), 3);
    }

    #[test]
    fn what_ssh_prints_without_v_is_written_back_and_nothing_else() {
        let info = 3;
        assert!(shown(
            "me@example.org: Permission denied (publickey).",
            info
        ));
        assert!(shown(
            "ssh: connect to host example.org port 22: Connection refused",
            info
        ));
        assert!(shown("Host key verification failed.", info));
        assert!(shown(
            "Warning: Permanently added 'example.org' (ED25519) to the list of known hosts.",
            info
        ));
        assert!(!shown(
            "debug1: Connecting to example.org [192.0.2.1] port 22.",
            info
        ));
        assert!(!shown("debug3: send packet: type 5", info));
        assert!(!shown(
            "OpenSSH_7.4p1, OpenSSL 1.0.2k-fips  26 Jan 2017",
            info
        ));
        assert!(!shown(
            "Authenticated to example.org ([192.0.2.1]:22) using \"publickey\".",
            info
        ));
        assert!(!shown(
            "Transferred: sent 3668, received 3776 bytes, in 0.0 seconds",
            info
        ));
        assert!(!shown(
            "Bytes per second: sent 341714.4, received 351775.8",
            info
        ));
    }

    #[test]
    fn a_quieter_level_drops_more() {
        let added =
            "Warning: Permanently added 'example.org' (ED25519) to the list of known hosts.";
        assert!(!shown(added, 2));
        assert!(shown("me@example.org: Permission denied (publickey).", 2));
        assert!(!shown("me@example.org: Permission denied (publickey).", 0));
        assert!(shown("debug1: Offering public key: k ED25519 SHA256:x", 5));
        assert!(!shown("debug2: x", 5));
    }

    #[test]
    fn started_as_ssh_is_the_link() {
        assert!(invoked_as_ssh(OsStr::new("ssh")));
        assert!(invoked_as_ssh(OsStr::new("/tmp/coral-ssh-ab12/ssh")));
        assert!(!invoked_as_ssh(OsStr::new("/usr/bin/coral-app")));
        assert!(!invoked_as_ssh(OsStr::new("ssh-keygen")));
    }
}
