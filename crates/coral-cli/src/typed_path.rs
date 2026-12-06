//! A path typed at a prompt, read from the folder the command was run in, as git reads one: git
//! runs at the top of the work tree, and read there, `README.md` typed in `docs` was the top
//! level's, which `discard` threw away.

use std::path::{Component, Path, PathBuf};

use coral_core::CoralError;
use coral_core::repo::RepoLocation;

// The folder the command was run in, or `--repo` names. A `.git` named there is the repository
// holding it, as `RepoLocation::discover` reads it, and a working tree added from it went inside
// `.git`.
fn folder(repo: &Path) -> &Path {
    match repo.file_name() {
        Some(name) if name == ".git" => repo.parent().unwrap_or(repo),
        _ => repo,
    }
}

// A file on disk: a patch, or the folder of a new working tree.
pub(crate) fn on_disk(repo: &Path, path: &Path) -> PathBuf {
    let joined = folder(repo).join(path);
    std::path::absolute(&joined).unwrap_or(joined)
}

// Paths in the work tree, as paths from its top. Left as typed where there is no work tree, or
// the folder is not inside it.
pub(crate) fn from_top(
    loc: &RepoLocation,
    repo: &Path,
    typed: &[String],
) -> Result<Vec<String>, CoralError> {
    let Some(workdir) = loc.workdir.as_deref() else {
        return Ok(typed.to_vec());
    };
    let top = workdir
        .canonicalize()
        .unwrap_or_else(|_| workdir.to_path_buf());
    let here = folder(repo).canonicalize();
    let Some(prefix) = here
        .ok()
        .and_then(|h| h.strip_prefix(&top).ok().map(Path::to_path_buf))
    else {
        return Ok(typed.to_vec());
    };
    let tops = [top, workdir.to_path_buf()];
    typed.iter().map(|t| inside(&tops, &prefix, t)).collect()
}

pub(crate) fn file_from_top(
    loc: &RepoLocation,
    repo: &Path,
    typed: &str,
) -> Result<String, CoralError> {
    let mut one = from_top(loc, repo, &[typed.to_owned()])?;
    Ok(one.pop().unwrap_or_default())
}

// One path from the top, `/`-separated as git writes them, and `.` for the top itself. An
// absolute one is matched against the top as git found it and as it was named, which differ
// where a symlink leads to it.
fn inside(tops: &[PathBuf], prefix: &Path, typed: &str) -> Result<String, CoralError> {
    let path = Path::new(typed);
    let from_top = if path.is_absolute() {
        lexical(path).and_then(|abs| {
            tops.iter()
                .find_map(|top| abs.strip_prefix(top).ok().map(Path::to_path_buf))
        })
    } else {
        lexical(&prefix.join(path))
    };
    let Some(from_top) = from_top else {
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
        names.push(name);
    }
    Ok(if names.is_empty() {
        ".".to_owned()
    } else {
        names.join("/")
    })
}

// `.` and `..` taken out the way git takes them out of a pathspec, by the names alone; `None`
// for a `..` past the start.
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
