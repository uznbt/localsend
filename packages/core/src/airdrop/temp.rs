//! A file that is removed when it goes out of scope.

use std::path::{Path, PathBuf};

/// Owns a temporary file and deletes it on drop, so a failed transfer leaves
/// nothing behind.
pub(crate) struct TempPath {
    path: PathBuf,
}

impl TempPath {
    pub(crate) fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempPath {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}
