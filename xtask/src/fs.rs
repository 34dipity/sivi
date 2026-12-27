//! The one owner of file reads and writes in the repository tasks.
//!
//! Every other module reads and writes through these functions, which name the path in each error.

use anyhow::{Context, Result};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

mod raw {
    #![expect(
        clippy::disallowed_methods,
        reason = "the repository tasks' one file owner forwards each call in a single statement"
    )]

    use std::path::Path;

    pub(super) fn read_to_string(path: &Path) -> std::io::Result<String> {
        std::fs::read_to_string(path)
    }

    pub(super) fn read(path: &Path) -> std::io::Result<Vec<u8>> {
        std::fs::read(path)
    }

    pub(super) fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        std::fs::write(path, bytes)
    }

    pub(super) fn create_new(path: &Path) -> std::io::Result<std::fs::File> {
        std::fs::File::create_new(path)
    }

    pub(super) fn create(path: &Path) -> std::io::Result<std::fs::File> {
        std::fs::File::create(path)
    }

    pub(super) fn copy(source: &Path, destination: &Path) -> std::io::Result<u64> {
        std::fs::copy(source, destination)
    }

    pub(super) fn create_dir(path: &Path) -> std::io::Result<()> {
        std::fs::DirBuilder::new().recursive(false).create(path)
    }

    pub(super) fn create_dir_all(path: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(path)
    }

    pub(super) fn remove_dir_all(path: &Path) -> std::io::Result<()> {
        std::fs::remove_dir_all(path)
    }
}

/// What a path names.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    File,
    Directory,
    Other,
}

/// Identifies a regular file or directory without following a symbolic link.
///
/// # Errors
///
/// Rejects a missing path, a link, and any other kind of entry.
pub fn entry_kind(path: &Path) -> Result<Kind> {
    let metadata =
        std::fs::symlink_metadata(path).with_context(|| format!("inspect {}", path.display()))?;
    if metadata.is_file() {
        Ok(Kind::File)
    } else if metadata.is_dir() {
        Ok(Kind::Directory)
    } else {
        anyhow::bail!("unsupported entry {}", path.display())
    }
}

/// The text of a file.
///
/// # Errors
///
/// Returns an error naming the path when it cannot be read as UTF-8 text.
pub fn read_to_string(path: &Path) -> Result<String> {
    raw::read_to_string(path).with_context(|| format!("read {}", path.display()))
}

/// The bytes of a file.
///
/// # Errors
///
/// Returns an error naming the path when it cannot be read.
pub fn read(path: &Path) -> Result<Vec<u8>> {
    raw::read(path).with_context(|| format!("read {}", path.display()))
}

/// Writes a file, creating its parent directories.
///
/// # Errors
///
/// Returns an error naming the path when a directory or the file cannot be written.
pub fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        create_dir_all(parent)?;
    }
    raw::write(path, bytes).with_context(|| format!("write {}", path.display()))
}

pub const EXECUTABLE_MODE: u32 = 0o755;
pub const DOCUMENT_MODE: u32 = 0o644;

/// Creates one archive file with the specified permissions on Unix.
///
/// # Errors
///
/// Rejects an unexpected mode, an existing entry, or a failed write.
pub fn write_new(path: &Path, bytes: &[u8], mode: u32) -> Result<()> {
    use std::io::Write;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;

    anyhow::ensure!(
        matches!(mode, EXECUTABLE_MODE | DOCUMENT_MODE),
        "invalid mode for {}",
        path.display()
    );
    let mut file = raw::create_new(path).with_context(|| format!("create {}", path.display()))?;
    file.write_all(bytes)
        .with_context(|| format!("write {}", path.display()))?;
    #[cfg(unix)]
    file.set_permissions(std::fs::Permissions::from_mode(mode))
        .with_context(|| format!("set permissions on {}", path.display()))?;
    file.sync_all()
        .with_context(|| format!("sync {}", path.display()))
}

/// Opens a new output stream, creating its parent directories.
///
/// # Errors
///
/// Reports an unavailable output path.
pub fn create(path: &Path) -> Result<std::fs::File> {
    if let Some(parent) = path.parent() {
        create_dir_all(parent)?;
    }
    raw::create(path).with_context(|| format!("create {}", path.display()))
}

/// Reserves a new directory without replacing an existing entry.
///
/// # Errors
///
/// Rejects an occupied path, a missing parent, or a failed directory creation.
pub fn create_fresh(path: &Path) -> Result<()> {
    raw::create_dir(path).with_context(|| format!("create a fresh directory at {}", path.display()))
}

/// Creates a directory and its parents.
///
/// # Errors
///
/// Returns an error naming the path when a directory cannot be created.
pub fn create_dir_all(path: &Path) -> Result<()> {
    raw::create_dir_all(path).with_context(|| format!("create {}", path.display()))
}

/// Removes a directory tree that may be absent.
///
/// # Errors
///
/// Returns an error naming the path when a present tree cannot be removed.
pub fn remove_dir_all(path: &Path) -> Result<()> {
    match raw::remove_dir_all(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).with_context(|| format!("remove {}", path.display())),
    }
}

/// What `path` names, or `None` when nothing is there.
///
/// # Errors
///
/// Returns an error naming the path when it is present but unreadable.
pub fn kind(path: &Path) -> Result<Option<Kind>> {
    match std::fs::metadata(path) {
        Ok(metadata) if metadata.is_file() => Ok(Some(Kind::File)),
        Ok(metadata) if metadata.is_dir() => Ok(Some(Kind::Directory)),
        Ok(_) => Ok(Some(Kind::Other)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("inspect {}", path.display())),
    }
}

/// Whether `path` names a directory.
///
/// # Errors
///
/// Returns an error naming the path when it is present but unreadable.
pub fn is_directory(path: &Path) -> Result<bool> {
    Ok(kind(path)? == Some(Kind::Directory))
}

/// Whether `path` names a file.
///
/// # Errors
///
/// Returns an error naming the path when it is present but unreadable.
pub fn is_file(path: &Path) -> Result<bool> {
    Ok(kind(path)? == Some(Kind::File))
}

/// The entries of a directory in name order, or none when the directory is absent.
///
/// # Errors
///
/// Returns an error naming the path when a present directory cannot be listed.
pub fn entries(directory: &Path) -> Result<Vec<PathBuf>> {
    let listing = match std::fs::read_dir(directory) {
        Ok(listing) => listing,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error).with_context(|| format!("list {}", directory.display())),
    };
    let mut paths = Vec::new();
    for entry in listing {
        let entry = entry.with_context(|| format!("list {}", directory.display()))?;
        paths.push(entry.path());
    }
    paths.sort();
    Ok(paths)
}

/// Every file below `directory` whose name ends with `suffix`, in path order.
///
/// # Errors
///
/// Returns an error naming the directory that cannot be listed.
pub fn files_with_suffix(directory: &Path, suffix: &str) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    collect(directory, suffix, &mut found)?;
    found.sort();
    Ok(found)
}

/// Copies corpus inputs into one job's writable directory.
///
/// # Errors
///
/// Reports missing or unreadable inputs without changing the source corpus.
pub fn copy_directory(source: &Path, destination: &Path) -> Result<()> {
    anyhow::ensure!(is_directory(source)?, "missing corpus {}", source.display());
    create_dir_all(destination)?;
    for path in entries(source)? {
        anyhow::ensure!(
            !std::fs::symlink_metadata(&path)?.file_type().is_symlink(),
            "corpus symlink {}",
            path.display()
        );
        let name = path.file_name().context("a corpus entry has a name")?;
        let target = destination.join(name);
        match kind(&path)? {
            Some(Kind::Directory) => copy_directory(&path, &target)?,
            Some(Kind::File) => {
                raw::copy(&path, &target)
                    .with_context(|| format!("copy corpus {}", path.display()))?;
            }
            Some(Kind::Other) | None => {
                anyhow::bail!("unsupported corpus input {}", path.display())
            }
        }
    }
    Ok(())
}

fn collect(directory: &Path, suffix: &str, found: &mut Vec<PathBuf>) -> Result<()> {
    for path in entries(directory)? {
        match kind(&path)? {
            Some(Kind::Directory) => collect(&path, suffix, found)?,
            Some(Kind::File) => {
                if path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.ends_with(suffix))
                {
                    found.push(path);
                }
            }
            Some(Kind::Other) | None => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Kind, entries, files_with_suffix, kind, read_to_string, remove_dir_all, write};

    #[test]
    fn archive_outputs_do_not_replace_existing_files_or_directories() {
        let workspace = tempfile::tempdir().unwrap();
        let output = workspace.path().join("archive");
        super::create_fresh(&output).unwrap();
        assert_eq!(
            entries(workspace.path()).unwrap(),
            std::slice::from_ref(&output)
        );
        super::create_fresh(&output).unwrap_err();
        let preserved = output.join("existing");
        write(&preserved, b"preserve").unwrap();
        super::create_fresh(&output).unwrap_err();
        super::create_fresh(&preserved).unwrap_err();
        assert_eq!(read_to_string(&preserved).unwrap(), "preserve");
        #[cfg(unix)]
        {
            let alias = workspace.path().join("alias");
            std::os::unix::fs::symlink(&output, &alias).unwrap();
            super::create_fresh(&alias).unwrap_err();
        }
    }

    #[test]
    fn fresh_files_preserve_their_permissions_and_reject_replacement() {
        let workspace = tempfile::tempdir().unwrap();
        for (name, mode) in [("binary", 0o755), ("license", 0o644)] {
            let path = workspace.path().join(name);
            super::write_new(&path, b"first", mode).unwrap();
            super::write_new(&path, b"replacement", mode).unwrap_err();
            assert_eq!(read_to_string(&path).unwrap(), "first");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let permissions = std::fs::metadata(&path).unwrap().permissions();
                assert_eq!(permissions.mode() & 0o7777, mode);
                let link = path.with_extension("link");
                std::os::unix::fs::symlink(&path, &link).unwrap();
                super::write_new(&link, b"replacement", mode).unwrap_err();
                assert_eq!(read_to_string(&path).unwrap(), "first");
            }
        }
        let invalid = workspace.path().join("unexpected");
        super::write_new(&invalid, b"bad", 0o4755).unwrap_err();
        assert_eq!(kind(&invalid).unwrap(), None);
    }

    #[test]
    fn notice_sources_must_be_real_files_or_directories() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let file = root.join("LICENSE");
        assert!(
            matches!(super::entry_kind(&file), Err(error) if error.to_string().contains("LICENSE"))
        );
        write(&file, b"SPDX").unwrap();
        assert_eq!(super::entry_kind(root).unwrap(), Kind::Directory);
        assert_eq!(super::entry_kind(&file).unwrap(), Kind::File);
        #[cfg(unix)]
        for (name, original) in [("linked", root), ("notice", file.as_path())] {
            let link = root.join(name);
            std::os::unix::fs::symlink(original, &link).unwrap();
            assert!(
                matches!(super::entry_kind(&link), Err(error) if error.to_string().contains(name))
            );
        }
    }

    #[test]
    fn files_are_written_read_listed_and_removed() {
        let directory = tempfile::tempdir().unwrap();
        let nested = directory.path().join("a/b/c_rules.rs");
        write(&nested, b"text").unwrap();
        assert_eq!(read_to_string(&nested).unwrap(), "text");
        assert_eq!(kind(&nested).unwrap(), Some(Kind::File));
        assert_eq!(
            kind(&directory.path().join("a")).unwrap(),
            Some(Kind::Directory)
        );
        assert_eq!(kind(&directory.path().join("missing")).unwrap(), None);
        write(&directory.path().join("a/other.rs"), b"").unwrap();
        let rules = files_with_suffix(directory.path(), "_rules.rs").unwrap();
        assert_eq!(rules, std::slice::from_ref(&nested));
        assert_eq!(
            entries(&directory.path().join("absent")).unwrap(),
            Vec::<std::path::PathBuf>::new()
        );
        remove_dir_all(&directory.path().join("a")).unwrap();
        assert_eq!(kind(&nested).unwrap(), None);
        remove_dir_all(&directory.path().join("a")).unwrap();
    }

    #[test]
    fn a_copied_corpus_is_writable_without_changing_its_source() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("source");
        let copied = directory.path().join("copy");
        write(&source.join("nested/seed"), b"text").unwrap();
        super::copy_directory(&source, &copied).unwrap();
        assert_eq!(read_to_string(&copied.join("nested/seed")).unwrap(), "text");
        write(&copied.join("nested/seed"), b"changed").unwrap();
        assert_eq!(read_to_string(&source.join("nested/seed")).unwrap(), "text");
    }
}
