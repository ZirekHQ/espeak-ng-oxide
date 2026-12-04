//! Shared loading for tests that need the repository's `espeak-ng-data`.

use std::fmt::Display;
use std::path::Path;

/// Loads from the repository's data, or returns `None` when the checkout has none.
///
/// # Panics
/// Panics when the data is there and `build` fails.
pub fn load<T, E: Display>(build: impl FnOnce(&Path) -> Result<T, E>) -> Option<T> {
    load_from(
        Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/espeak-ng-data")),
        build,
    )
}

/// [`load`] for the data directory `dir`.
///
/// # Panics
/// Panics when `dir` is a directory and `build` fails.
pub fn load_from<T, E: Display>(
    dir: &Path,
    build: impl FnOnce(&Path) -> Result<T, E>,
) -> Option<T> {
    if !dir.is_dir() {
        eprintln!("[SKIP] no data directory at {}", dir.display());
        return None;
    }
    match build(dir) {
        Ok(loaded) => Some(loaded),
        Err(error) => panic!("loading from {} failed: {error}", dir.display()),
    }
}
