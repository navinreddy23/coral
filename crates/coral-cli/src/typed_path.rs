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
    // Trimmed, as the key is read: ` ~/k` was joined to the folder as a name starting with a
    // space.
    let typed = typed.trim();
    // From the root, not only absolute: on Windows a path with no drive, Git Bash's
    // `/c/Users/me/.ssh/id` say, is not absolute, and joined to the folder it took that folder's
    // drive, where ssh found no key.
    if typed.is_empty() || typed.starts_with('~') || Path::new(typed).has_root() {
        return typed.to_owned();
    }
    on_disk(repo, Path::new(typed))
        .into_os_string()
        .into_string()
        .unwrap_or_else(|_| typed.to_owned())
}

// A clone's source, a local path read from the folder it was typed in, and kept with its `..` as
// git keeps it: git runs the clone in the folder it clones into, where `../x.git` named another
// repository. A URL, or `host:path` for ssh, is left as it is, told apart as git tells them
// (connect.c, `url_is_local_not_ssh`), unless a repository is there by that name, which git
// takes first: read in the folder cloned into, `x:y` went to an ssh host `x`.
pub(crate) fn clone_source(repo: &Path, url: &str) -> String {
    let local = !url.contains("://")
        && url
            .find(':')
            .is_none_or(|colon| url.find('/').is_some_and(|slash| slash < colon));
    if url.is_empty()
        || Path::new(url).is_absolute()
        || !(local || names_a_repository(&folder(repo).join(url)))
    {
        return url.to_owned();
    }
    on_disk(repo, Path::new(url))
        .into_os_string()
        .into_string()
        .unwrap_or_else(|_| url.to_owned())
}

// The folder git names a clone after: a bundle file's, read from the folder it was typed in,
// loses `.bundle`.
pub(crate) fn clone_name(repo: &Path, url: &str) -> String {
    let bundle = coral_core::create::is_bundle_file(&folder(repo).join(url));
    coral_core::create::name_from_url(url, bundle)
}

// Where git finds a clone's source before reading it as a URL (clone.c, `get_repo_path_1`): a
// repository or a file naming one at the path, with `/.git`, `.git/.git` or `.git`, or a bundle.
fn names_a_repository(at: &Path) -> bool {
    let with = |suffix: &str| {
        let mut path = at.as_os_str().to_owned();
        path.push(suffix);
        PathBuf::from(path)
    };
    ["/.git", "", ".git/.git", ".git", ".bundle"]
        .into_iter()
        .map(with)
        .any(|path| path.is_file() || path.join("HEAD").is_file())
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

// The folder a search reads its paths from, from the top, for git to run in: git places a
// pathspec there itself, magic and patterns included, where joining the folder in as text
// matched a folder named `[id]` as a pattern and ran `:!x` from the top.
pub(crate) fn search_folder(
    loc: &RepoLocation,
    repo: &Path,
    typed: &[String],
) -> Result<PathBuf, CoralError> {
    refuse_empty(typed)?;
    Ok(place_of(loc, repo)
        .map(|(_, prefix)| prefix)
        .unwrap_or_default())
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

// A path from the top, and whether it was typed as a folder's, with a trailing `/`.
struct Placed {
    names: Vec<String>,
    folder_only: bool,
}

impl Placed {
    // `/`-separated as git writes them, and `.` for the top itself. A trailing `/` stays: git
    // matches `foo/` to a folder alone, and dropped, `discard foo/` threw away the file `foo`'s
    // edit where git refuses.
    fn joined(&self) -> String {
        if self.names.is_empty() {
            return ".".to_owned();
        }
        let joined = self.names.join("/");
        if self.folder_only {
            format!("{joined}/")
        } else {
            joined
        }
    }
}

fn inside(top: &Path, prefix: &Path, typed: &str) -> Result<Placed, CoralError> {
    let path = Path::new(typed);
    let found = if path.is_absolute() {
        from_absolute(top, path)
    } else {
        from_folder(prefix, path)
    };
    let Some(from_top) = found else {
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
    // A `.` or `..` last is a folder's too: git reads `.` typed in `foo` as `foo/`, and climbing
    // back out of a name, `foo/x/..`, the same way.
    let folder_only = typed.ends_with(std::path::is_separator)
        || typed.ends_with("/.")
        || matches!(
            path.components().next_back(),
            Some(Component::CurDir | Component::ParentDir)
        );
    Ok(Placed { names, folder_only })
}

// `.` and `..` taken out the way git takes them out of a pathspec, by the names alone; `None` for
// a `..` past the top.
fn from_folder(prefix: &Path, path: &Path) -> Option<PathBuf> {
    let mut names: Vec<&OsStr> = prefix.components().map(Component::as_os_str).collect();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                names.pop()?;
            }
            other => names.push(other.as_os_str()),
        }
    }
    Some(names.iter().collect())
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
