//! A path typed at a prompt, read from the folder the command was run in, as git reads one: git
//! runs at the top of the work tree, and read there, `README.md` typed in `docs` was the top
//! level's, which `discard` threw away.

use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

use coral_core::CoralError;
use coral_core::repo::RepoLocation;

// The folder the command was run in, or `--repo` names. A `.git` named there is the repository
// holding it, as `RepoLocation::discover` reads it, and a working tree added from it went inside
// `.git`. A `.git` named alone is the folder it was typed in: the empty name before it could not
// be found, and paths were read from the top instead.
fn folder(repo: &Path) -> &Path {
    match repo.file_name() {
        Some(name) if name == ".git" => match repo.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent,
            _ => Path::new("."),
        },
        _ => repo,
    }
}

// A file on disk: a patch, a key, or the folder of a new working tree.
pub(crate) fn on_disk(repo: &Path, path: &Path) -> PathBuf {
    let joined = folder(repo).join(path);
    std::path::absolute(&joined).unwrap_or(joined)
}

// A key for ssh, which runs in another folder than the one it was typed in: a relative one was
// looked for in the submodule's clone. A `~` is left for ssh, which expands it itself, and an
// empty one for the command to treat as none.
pub(crate) fn key_file(repo: &Path, typed: &str) -> String {
    if typed.trim().is_empty() || typed.starts_with('~') || Path::new(typed).is_absolute() {
        return typed.to_owned();
    }
    on_disk(repo, Path::new(typed))
        .into_os_string()
        .into_string()
        .unwrap_or_else(|_| typed.to_owned())
}

// Paths in the work tree, as paths from its top. Left as typed where there is no work tree, or
// the folder is not inside it.
pub(crate) fn from_top(
    loc: &RepoLocation,
    repo: &Path,
    typed: &[String],
) -> Result<Vec<String>, CoralError> {
    refuse_empty(typed)?;
    let Some((top, prefix)) = place_of(loc, repo) else {
        return Ok(typed.to_vec());
    };
    typed
        .iter()
        .map(|t| inside(&top, &prefix, t).map(|p| p.joined()))
        .collect()
}

pub(crate) fn file_from_top(
    loc: &RepoLocation,
    repo: &Path,
    typed: &str,
) -> Result<String, CoralError> {
    let mut one = from_top(loc, repo, &[typed.to_owned()])?;
    Ok(one.pop().unwrap_or_default())
}

// Pathspecs for a search, which git reads as patterns. The folder's own names are matched as they
// are, as git matches them: joined in as text, a folder named `[id]` matched `d` and `i` too. One
// with magic (`:/`, `:!`) is left as typed, and nothing typed is the folder itself, as git
// searches it there.
pub(crate) fn pathspecs(
    loc: &RepoLocation,
    repo: &Path,
    typed: &[String],
) -> Result<Vec<String>, CoralError> {
    refuse_empty(typed)?;
    let Some((top, prefix)) = place_of(loc, repo) else {
        return Ok(typed.to_vec());
    };
    if typed.is_empty() && prefix.as_os_str().is_empty() {
        return Ok(Vec::new());
    }
    let here = [".".to_owned()];
    let typed = if typed.is_empty() { &here[..] } else { typed };
    typed
        .iter()
        .map(|t| {
            if t.starts_with(':') {
                Ok(t.clone())
            } else {
                inside(&top, &prefix, t).map(|p| p.pathspec())
            }
        })
        .collect()
}

// git refuses an empty path, and a pathspec of nothing matched every file: `discard ''`, or a
// shell variable left unset, threw every edit away.
fn refuse_empty(typed: &[String]) -> Result<(), CoralError> {
    if typed.iter().any(String::is_empty) {
        return Err(CoralError::Refused {
            label: "read that path",
            detail: "an empty path names no file".to_owned(),
        });
    }
    Ok(())
}

// The top of the work tree as git found it, and the folder within it, or `None` where paths are
// left as typed.
fn place_of(loc: &RepoLocation, repo: &Path) -> Option<(PathBuf, PathBuf)> {
    let workdir = loc.workdir.as_deref()?;
    let top = workdir
        .canonicalize()
        .unwrap_or_else(|_| workdir.to_path_buf());
    let here = folder(repo).canonicalize().ok()?;
    let prefix = here.strip_prefix(&top).ok()?.to_path_buf();
    Some((top, prefix))
}

// A path from the top, and how many of its leading names are the folder's rather than typed.
struct Placed {
    names: Vec<String>,
    folder: usize,
}

impl Placed {
    // `/`-separated as git writes them, and `.` for the top itself.
    fn joined(&self) -> String {
        if self.names.is_empty() {
            return ".".to_owned();
        }
        self.names.join("/")
    }

    // Literal where nothing typed is a pattern, since git searching a commit matched no folder
    // named with its pattern characters escaped; escaped only around a pattern typed in it.
    fn pathspec(&self) -> String {
        let (folder, typed) = self.names.split_at(self.folder);
        let joined = self.joined();
        if !folder.iter().any(|name| patterned(name)) {
            // A folder named `:x` at the top read as magic: `./` keeps it a name.
            return if joined.starts_with(':') {
                format!("./{joined}")
            } else {
                joined
            };
        }
        if !typed.iter().any(|name| patterned(name)) {
            return format!(":(literal){joined}");
        }
        let escaped: Vec<String> = folder.iter().map(|name| glob_escaped(name)).collect();
        [escaped, typed.to_vec()].concat().join("/")
    }
}

fn patterned(name: &str) -> bool {
    name.contains(['*', '?', '[', '\\'])
}

fn glob_escaped(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if matches!(c, '*' | '?' | '[' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn inside(top: &Path, prefix: &Path, typed: &str) -> Result<Placed, CoralError> {
    let path = Path::new(typed);
    let found = if path.is_absolute() {
        from_absolute(top, path).map(|rest| (rest, 0))
    } else {
        from_folder(prefix, path)
    };
    let Some((from_top, folder)) = found else {
        return Err(CoralError::Refused {
            label: "read that path",
            detail: format!("{typed} is outside the repository"),
        });
    };
    let mut names = Vec::new();
    for name in from_top.components() {
        let Some(name) = name.as_os_str().to_str() else {
            return Err(CoralError::Refused {
                label: "read that path",
                detail: format!("the folder {typed} is read from is not named in UTF-8"),
            });
        };
        names.push(name.to_owned());
    }
    Ok(Placed { names, folder })
}

// `.` and `..` taken out the way git takes them out of a pathspec, by the names alone, with how
// many of the names left are the folder's; `None` for a `..` past the top.
fn from_folder(prefix: &Path, path: &Path) -> Option<(PathBuf, usize)> {
    let mut names: Vec<&OsStr> = prefix.components().map(Component::as_os_str).collect();
    let mut folder = names.len();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                names.pop()?;
                folder = folder.min(names.len());
            }
            other => names.push(other.as_os_str()),
        }
    }
    Some((names.iter().collect(), folder))
}

// By its names where it starts with the top, and otherwise as git's setup.c
// (abspath_part_inside_repo) finds it: at the first leading part that is the top once its links
// are followed. Reached through a link to the repository, it was refused as outside it.
fn from_absolute(top: &Path, path: &Path) -> Option<PathBuf> {
    let abs = lexical(path)?;
    if let Ok(rest) = abs.strip_prefix(top) {
        return Some(rest.to_path_buf());
    }
    let mut at = PathBuf::new();
    let mut parts = abs.components();
    while let Some(part) = parts.next() {
        at.push(part);
        if at.canonicalize().is_ok_and(|real| real == top) {
            return Some(parts.as_path().to_path_buf());
        }
    }
    None
}

// `.` and `..` taken out of an absolute path by the names alone; `None` for a `..` past the root.
fn lexical(path: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    let mut depth = 0usize;
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                depth = depth.checked_sub(1)?;
                out.pop();
            }
            Component::Normal(name) => {
                out.push(name);
                depth += 1;
            }
            root => out.push(root.as_os_str()),
        }
    }
    Some(out)
}
