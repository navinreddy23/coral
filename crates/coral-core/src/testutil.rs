use std::path::{Path, PathBuf};
use std::process::Command;

/// A throwaway repository built by shelling out to git, with every source of machine-specific
/// variation pinned so snapshots are byte-stable across developers and CI.
pub struct TestRepo {
    dir: tempfile::TempDir,
}

const EPOCH: &str = "2005-04-07T15:13:13-07:00";

impl TestRepo {
    /// Creates an empty repository whose initial branch is `main`.
    ///
    /// # Panics
    /// If git is missing or `git init` fails — a broken fixture is a broken test run, not a
    /// condition callers can handle.
    #[must_use]
    pub fn new() -> Self {
        let repo = Self {
            dir: tempfile::tempdir().expect("temp dir"),
        };
        repo.git(["init", "--initial-branch=main", "--quiet"]);
        repo.git(["config", "user.name", "Coral Fixture"]);
        repo.git(["config", "user.email", "fixture@coral.test"]);
        repo.git(["config", "core.autocrlf", "false"]);
        repo.git(["config", "commit.gpgsign", "false"]);
        repo
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    /// Writes a file relative to the worktree root, creating parent directories.
    ///
    /// # Panics
    /// If the write fails.
    #[must_use]
    pub fn write(self, rel: &str, contents: &str) -> Self {
        let full: PathBuf = self.dir.path().join(rel);
        if let Some(parent) = full.parent() {
            std::fs::create_dir_all(parent).expect("create parent");
        }
        std::fs::write(full, contents).expect("write fixture file");
        self
    }

    /// Stages everything and commits with fixed author and committer timestamps.
    ///
    /// # Panics
    /// If git fails.
    #[must_use]
    pub fn commit(self, message: &str) -> Self {
        self.git(["add", "--all"]);
        self.git(["commit", "--quiet", "--allow-empty", "-m", message]);
        self
    }

    /// Runs git and returns trimmed stdout.
    ///
    /// # Panics
    /// If the command cannot be spawned or exits non-zero.
    pub fn git<I, S>(&self, args: I) -> String
    where
        I: IntoIterator<Item = S>,
        S: AsRef<std::ffi::OsStr>,
    {
        String::from_utf8_lossy(&self.git_bytes(args))
            .trim()
            .to_owned()
    }

    /// As [`git`](Self::git), with the author and committer dated `hours` after a fixed
    /// moment instead of at the one every other fixture commit shares.
    ///
    /// For histories whose order is decided by when things were committed, as a history made
    /// by people's is: with one timestamp for everything, every choice the date order makes is
    /// a tie.
    ///
    /// # Panics
    /// If the command cannot be spawned or exits non-zero.
    pub fn git_at<I, S>(&self, hours: u32, args: I) -> String
    where
        I: IntoIterator<Item = S>,
        S: AsRef<std::ffi::OsStr>,
    {
        let when = format!("@{} +0000", 1_700_000_000 + u64::from(hours) * 3600);
        let out = self
            .command(args)
            .env("GIT_AUTHOR_DATE", &when)
            .env("GIT_COMMITTER_DATE", &when)
            .output()
            .expect("spawn git");
        assert!(
            out.status.success(),
            "git failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    /// Raw stdout, for NUL-delimited output that must not be trimmed or lossily decoded.
    ///
    /// # Panics
    /// If the command cannot be spawned or exits non-zero.
    pub fn git_bytes<I, S>(&self, args: I) -> Vec<u8>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<std::ffi::OsStr>,
    {
        let out = self.command(args).output().expect("spawn git");
        assert!(
            out.status.success(),
            "git failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        out.stdout
    }

    /// One hermetic git invocation. Unlike the engine's runner, a fixture ignores the
    /// developer's global and system config entirely and pins both identities and dates.
    /// A git invocation with the fixture's hermetic environment, for the cases a test has to
    /// run itself: a command that exits non-zero on purpose, which [`git`](Self::git) panics on.
    ///
    /// # Panics
    /// Never; the command is returned unstarted.
    pub fn command<I, S>(&self, args: I) -> Command
    where
        I: IntoIterator<Item = S>,
        S: AsRef<std::ffi::OsStr>,
    {
        let mut c = Command::new("git");
        c.current_dir(self.dir.path())
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_SYSTEM", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "Coral Fixture")
            .env("GIT_AUTHOR_EMAIL", "fixture@coral.test")
            .env("GIT_AUTHOR_DATE", EPOCH)
            .env("GIT_COMMITTER_NAME", "Coral Fixture")
            .env("GIT_COMMITTER_EMAIL", "fixture@coral.test")
            .env("GIT_COMMITTER_DATE", EPOCH)
            .env("LC_ALL", "C");
        c
    }
}

impl Default for TestRepo {
    fn default() -> Self {
        Self::new()
    }
}

/// A bare repository holding `main`, and a working repository that pushes to it as `origin`.
///
/// The bare repository lives in its own directory, never inside the worktree: `git add --all`
/// would otherwise sweep it into the index, and every later push would dirty the worktree.
/// The returned `TempDir` owns it and must be kept alive.
///
/// # Panics
/// If git fails.
#[must_use]
pub fn with_origin() -> (TestRepo, tempfile::TempDir, PathBuf) {
    let repo = TestRepo::new().write("f.txt", "one\n").commit("first");
    let home = tempfile::tempdir().expect("temp dir");
    let origin = home.path().join("origin.git");

    repo.git([
        "init",
        "--quiet",
        "--bare",
        origin.to_str().expect("utf-8 path"),
    ]);
    // `init --bare` leaves HEAD on master, so cloning a repo that only has main would produce
    // an unborn branch. Hosting providers set this; the fixture must too.
    repo.git([
        "--git-dir",
        origin.to_str().expect("utf-8 path"),
        "symbolic-ref",
        "HEAD",
        "refs/heads/main",
    ]);
    repo.git([
        "remote",
        "add",
        "origin",
        origin.to_str().expect("utf-8 path"),
    ]);
    repo.git(["push", "--quiet", "--set-upstream", "origin", "main"]);
    (repo, home, origin)
}

/// A second working copy of a bare repository, standing in for another person.
///
/// Not a [`TestRepo`]: that initialises its directory, and git will not clone into one that is
/// not empty.
pub struct Teammate {
    dir: tempfile::TempDir,
    email: &'static str,
}

impl Teammate {
    /// Someone else, who commits as `other@coral.test`.
    ///
    /// # Panics
    /// If the clone fails.
    #[must_use]
    pub fn of(origin: &Path) -> Self {
        Self::committing_as(origin, "other@coral.test")
    }

    /// A clone that commits as `email`: the same person as a [`TestRepo`] on another machine,
    /// given that one's `fixture@coral.test`.
    ///
    /// # Panics
    /// If the clone fails.
    #[must_use]
    pub fn committing_as(origin: &Path, email: &'static str) -> Self {
        let teammate = Self {
            dir: tempfile::tempdir().expect("temp dir"),
            email,
        };
        let origin = origin.to_str().expect("utf-8 path");
        teammate.run(teammate.dir.path(), &["clone", "--quiet", origin, "work"]);
        teammate.git(&["config", "user.name", "Other"]);
        teammate.git(&["config", "user.email", email]);
        teammate
    }

    #[must_use]
    pub fn path(&self) -> PathBuf {
        self.dir.path().join("work")
    }

    /// # Panics
    /// If the write fails.
    pub fn write(&self, rel: &str, contents: &str) {
        std::fs::write(self.path().join(rel), contents).expect("write");
    }

    /// # Panics
    /// If git fails.
    pub fn git(&self, args: &[&str]) {
        self.run(&self.path(), args);
    }

    fn run(&self, at: &Path, args: &[&str]) {
        let out = Command::new("git")
            .current_dir(at)
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_SYSTEM", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "Other")
            .env("GIT_AUTHOR_EMAIL", self.email)
            .env("GIT_COMMITTER_NAME", "Other")
            .env("GIT_COMMITTER_EMAIL", self.email)
            .env("LC_ALL", "C")
            .output()
            .expect("spawn git");
        assert!(
            out.status.success(),
            "git {args:?}: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

/// Writes a program a test runs, from another process.
///
/// A file this process holds open to write is held by every child any thread forks meanwhile,
/// until that child execs, and running it then fails with "Text file busy" (ETXTBSY; see
/// <https://github.com/golang/go/issues/22315>). These tests spawn from many threads at once.
/// Written by `sh`, the handle is that process's alone.
///
/// # Panics
/// If `sh` cannot write it.
#[cfg(unix)]
pub fn executable(path: &Path, body: impl AsRef<[u8]>) {
    use std::io::Write as _;
    let mut sh = Command::new("sh")
        .args(["-c", "cat > \"$0\" && chmod 755 \"$0\""])
        .arg(path)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .expect("spawn sh");
    sh.stdin
        .take()
        .expect("piped")
        .write_all(body.as_ref())
        .expect("write the program");
    assert!(
        sh.wait().expect("wait for sh").success(),
        "write {}",
        path.display()
    );
}
