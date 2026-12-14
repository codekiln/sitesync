//! Folders and files the harness writes outside the repository: folders
//! with mode 700, files with mode 600, written through a temporary file and
//! a rename. A folder that is a symbolic link, lies inside a git working
//! tree, or that another user can write is refused, as the core refuses
//! such an adapters file.

use sitesync_sdk::site::worktree_of;
use std::fs;
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};

/// Refuse a path that is relative, holds `.` or `..`, or reaches its
/// target through a symbolic link.
fn plain(p: &Path) -> Result<(), String> {
    if !p.is_absolute() {
        return Err(format!("{}: not an absolute path", p.display()));
    }
    if p.components()
        .any(|c| matches!(c, Component::CurDir | Component::ParentDir))
    {
        return Err(format!("{}: holds . or ..", p.display()));
    }
    Ok(())
}

fn others_cannot_write(p: &Path) -> Result<(), String> {
    let mode = fs::metadata(p)
        .map_err(|e| format!("{}: {e}", p.display()))?
        .permissions()
        .mode();
    if mode & 0o022 != 0 {
        return Err(format!(
            "{}: users other than its owner can write it (mode {:o})",
            p.display(),
            mode & 0o7777
        ));
    }
    Ok(())
}

/// Check a folder the harness keeps its state in, without creating it.
pub fn check_dir(p: &Path) -> Result<(), String> {
    plain(p)?;
    let meta = fs::symlink_metadata(p).map_err(|e| format!("{}: {e}", p.display()))?;
    if meta.file_type().is_symlink() {
        return Err(format!("{}: is a symbolic link; refusing", p.display()));
    }
    if !meta.is_dir() {
        return Err(format!("{}: not a folder", p.display()));
    }
    let real = fs::canonicalize(p).map_err(|e| format!("{}: {e}", p.display()))?;
    if real != p {
        return Err(format!(
            "{}: passes through a symbolic link (it is {})",
            p.display(),
            real.display()
        ));
    }
    if let Some(tree) = worktree_of(p) {
        return Err(format!(
            "{}: inside the git working tree {}; it must live outside every repository",
            p.display(),
            tree.display()
        ));
    }
    others_cannot_write(p)
}

/// Make a folder with mode 700 when it is missing, then check it.
pub fn secure_dir(p: &Path) -> Result<PathBuf, String> {
    plain(p)?;
    if fs::symlink_metadata(p).is_err() {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(p)
            .map_err(|e| format!("{}: {e}", p.display()))?;
    }
    check_dir(p)?;
    Ok(p.to_path_buf())
}

/// Write a file with mode 600 through a temporary file beside it and a
/// rename, in a folder [`check_dir`] accepts.
pub fn write_private(p: &Path, bytes: &[u8]) -> Result<(), String> {
    let dir = p
        .parent()
        .ok_or_else(|| format!("{}: has no folder", p.display()))?;
    check_dir(dir)?;
    if let Ok(m) = fs::symlink_metadata(p)
        && !m.is_file()
    {
        return Err(format!("{}: not a regular file", p.display()));
    }
    let name = p
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| format!("{}: not a file path", p.display()))?;
    let tmp = dir.join(format!(".{name}.tmp"));
    let _ = fs::remove_file(&tmp);
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)
        .map_err(|e| format!("{}: {e}", tmp.display()))?;
    f.write_all(bytes)
        .and_then(|_| f.sync_all())
        .map_err(|e| format!("{}: {e}", tmp.display()))?;
    fs::rename(&tmp, p).map_err(|e| format!("{}: {e}", p.display()))
}

/// Read a file the harness wrote, refusing a link and a file another user
/// can write.
pub fn read_private(p: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::symlink_metadata(p) {
        Err(_) => Ok(None),
        Ok(m) if m.file_type().is_symlink() => {
            Err(format!("{}: is a symbolic link; refusing", p.display()))
        }
        Ok(m) if !m.is_file() => Err(format!("{}: not a regular file", p.display())),
        Ok(m) if m.len() > 16 << 20 => Err(format!("{}: larger than 16 MiB", p.display())),
        Ok(_) => {
            others_cannot_write(p)?;
            fs::read(p)
                .map(Some)
                .map_err(|e| format!("{}: {e}", p.display()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sitesync-live-fsx-{name}"));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        fs::canonicalize(&d).unwrap()
    }

    #[test]
    fn a_folder_is_made_with_mode_700_and_a_file_with_600() {
        let d = tmp("modes").join("a/b");
        secure_dir(&d).unwrap();
        let m = fs::metadata(&d).unwrap().permissions().mode() & 0o777;
        assert_eq!(m, 0o700);
        write_private(&d.join("f.json"), b"{}").unwrap();
        let m = fs::metadata(d.join("f.json")).unwrap().permissions().mode() & 0o777;
        assert_eq!(m, 0o600);
    }

    #[test]
    fn a_state_folder_behind_a_symbolic_link_is_refused() {
        let d = tmp("link");
        fs::create_dir(d.join("real")).unwrap();
        std::os::unix::fs::symlink(d.join("real"), d.join("link")).unwrap();
        assert!(
            secure_dir(&d.join("link"))
                .unwrap_err()
                .contains("symbolic link")
        );
        assert!(
            secure_dir(&d.join("link/sub"))
                .unwrap_err()
                .contains("symbolic link")
        );
    }

    #[test]
    fn a_state_folder_inside_a_git_working_tree_is_refused() {
        let d = tmp("tree");
        fs::create_dir(d.join(".git")).unwrap();
        let e = secure_dir(&d.join("state")).unwrap_err();
        assert!(e.contains("working tree"), "{e}");
    }

    #[test]
    fn a_state_folder_others_can_write_is_refused() {
        let d = tmp("writable").join("s");
        secure_dir(&d).unwrap();
        fs::set_permissions(&d, fs::Permissions::from_mode(0o777)).unwrap();
        assert!(secure_dir(&d).unwrap_err().contains("other than its owner"));
    }

    #[test]
    fn a_relative_state_folder_is_refused() {
        assert!(secure_dir(Path::new("state")).is_err());
        assert!(secure_dir(Path::new("/tmp/../etc")).is_err());
    }

    #[test]
    fn a_file_that_is_a_link_is_not_read() {
        let d = tmp("readlink");
        fs::write(d.join("real"), "x").unwrap();
        std::os::unix::fs::symlink(d.join("real"), d.join("f")).unwrap();
        assert!(read_private(&d.join("f")).is_err());
        assert!(write_private(&d.join("f"), b"y").is_err());
    }
}
