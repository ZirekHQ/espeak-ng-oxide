#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::Command;

struct DataDir(PathBuf);

impl DataDir {
    fn with_empty_phondata() -> std::io::Result<Self> {
        let root =
            std::env::temp_dir().join(format!("espeak-empty-phondata-{}", std::process::id()));
        std::fs::create_dir(&root)?;
        let dir = DataDir(root);
        let data = dir.0.join("espeak-ng-data");
        std::fs::create_dir(&data)?;
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("espeak-ng-data");
        for entry in std::fs::read_dir(source)? {
            let entry = entry?;
            if entry.file_name() != "phondata" {
                std::os::unix::fs::symlink(entry.path(), data.join(entry.file_name()))?;
            }
        }
        std::fs::write(data.join("phondata"), [])?;
        Ok(dir)
    }
}

impl Drop for DataDir {
    fn drop(&mut self) {
        if let Err(err) = std::fs::remove_dir_all(&self.0) {
            eprintln!("cannot remove {}: {err}", self.0.display());
        }
    }
}

#[test]
fn synthesis_with_empty_phondata_fails_and_names_the_file() {
    let dir = DataDir::with_empty_phondata().expect("data dir");
    let out = Command::new(env!("CARGO_BIN_EXE_espeak_cli"))
        .arg(format!("--path={}", dir.0.display()))
        .env("ESPEAK_DATA_PATH", &dir.0)
        .args(["--stdout", "hello"])
        .output()
        .expect("spawn");
    let stderr = String::from_utf8_lossy(&out.stderr);

    assert!(
        !out.status.success(),
        "exit 0 with {} bytes",
        out.stdout.len()
    );
    assert!(stderr.contains("phondata"), "stderr: {stderr}");
}
