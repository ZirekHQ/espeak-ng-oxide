use std::fs::{self, DirEntry, Metadata};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use super::{parse_voice_file, VoiceEntry};

/// Longer than the coarsest file time, so a later write always changes the time.
const SETTLED_AFTER: Duration = Duration::from_secs(3);

static LISTINGS: Mutex<Vec<Listing>> = Mutex::new(Vec::new());

struct Listing {
    root: PathBuf,
    files: Vec<VoiceFile>,
    voices: Arc<[VoiceEntry]>,
}

#[derive(PartialEq)]
struct VoiceFile {
    path: PathBuf,
    stamp: Option<(SystemTime, u64)>,
}

/// Every voice file under `root`, in directory order. Files are read again only when one of them
/// was added, removed or changed since the last call.
pub(super) fn voices_under(root: &Path) -> Arc<[VoiceEntry]> {
    let now = SystemTime::now();
    let mut files = Vec::new();
    collect_files(root, &mut files);
    let key = std::path::absolute(root).unwrap_or_else(|_| root.to_path_buf());
    remembered(&key, &files).unwrap_or_else(|| {
        let voices = read_voices(root, &files);
        if files.iter().all(|file| file.is_settled(now)) {
            remember(key, files, Arc::clone(&voices));
        }
        voices
    })
}

fn read_voices(root: &Path, files: &[VoiceFile]) -> Arc<[VoiceEntry]> {
    files
        .iter()
        .filter_map(|file| parse_voice_file(root, &file.path))
        .collect()
}

fn collect_files(dir: &Path, files: &mut Vec<VoiceFile>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let (path, metadata) = (entry.path(), target_metadata(&entry));
        if metadata.as_ref().is_some_and(Metadata::is_dir) {
            collect_files(&path, files);
        } else {
            let stamp = metadata.and_then(|m| Some((m.modified().ok()?, m.len())));
            files.push(VoiceFile { path, stamp });
        }
    }
}

fn target_metadata(entry: &DirEntry) -> Option<Metadata> {
    let metadata = entry.metadata().ok()?;
    if metadata.is_symlink() {
        return fs::metadata(entry.path()).ok();
    }
    Some(metadata)
}

impl VoiceFile {
    fn is_settled(&self, now: SystemTime) -> bool {
        self.stamp
            .and_then(|(modified, _)| now.duration_since(modified).ok())
            .is_some_and(|age| age > SETTLED_AFTER)
    }
}

fn remembered(root: &Path, files: &[VoiceFile]) -> Option<Arc<[VoiceEntry]>> {
    listings()
        .iter()
        .find(|listing| listing.root == root && listing.files == files)
        .map(|listing| Arc::clone(&listing.voices))
}

fn remember(root: PathBuf, files: Vec<VoiceFile>, voices: Arc<[VoiceEntry]>) {
    let mut listings = listings();
    listings.retain(|listing| listing.root != root);
    listings.push(Listing {
        root,
        files,
        voices,
    });
}

fn listings() -> MutexGuard<'static, Vec<Listing>> {
    LISTINGS.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONG_AGO: Duration = Duration::from_secs(3600);

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!("voices-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(root.join("gmw")).expect("create folder");
            Folder(root)
        }

        fn write(&self, file: &str, language: &str, age: Duration) {
            let path = self.0.join(file);
            fs::write(&path, format!("name {file}\nlanguage {language}\n")).expect("write voice");
            let file = fs::File::options()
                .write(true)
                .open(&path)
                .expect("open voice");
            file.set_modified(SystemTime::now() - age)
                .expect("set time");
        }

        fn languages(&self) -> Vec<String> {
            let voices = voices_under(&self.0);
            let mut languages: Vec<_> = voices.iter().map(|v| v.language.clone()).collect();
            languages.sort();
            languages
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn unchanged_files_are_read_once() {
        let folder = Folder::new("once");
        folder.write("gmw/en", "en", LONG_AGO);
        let first = voices_under(&folder.0);
        assert_eq!(first.len(), 1);
        assert!(Arc::ptr_eq(&first, &voices_under(&folder.0)));
    }

    #[test]
    fn added_changed_and_removed_files_are_seen() {
        let folder = Folder::new("changes");
        folder.write("gmw/en", "en", LONG_AGO);
        assert_eq!(folder.languages(), ["en"]);
        folder.write("gmw/de", "de", LONG_AGO);
        assert_eq!(folder.languages(), ["de", "en"]);
        folder.write("gmw/en", "nl", LONG_AGO / 2);
        assert_eq!(folder.languages(), ["de", "nl"]);
        fs::remove_file(folder.0.join("gmw/de")).expect("remove voice");
        assert_eq!(folder.languages(), ["nl"]);
    }

    #[test]
    fn a_folder_filled_after_the_first_call_is_seen() {
        let folder = Folder::new("filled");
        assert!(folder.languages().is_empty());
        folder.write("gmw/en", "en", LONG_AGO);
        assert_eq!(folder.languages(), ["en"]);
    }

    #[test]
    fn files_written_just_now_are_read_again() {
        let folder = Folder::new("recent");
        folder.write("gmw/en", "en", Duration::ZERO);
        let first = voices_under(&folder.0);
        assert_eq!(first.len(), 1);
        assert!(!Arc::ptr_eq(&first, &voices_under(&folder.0)));
    }
}
