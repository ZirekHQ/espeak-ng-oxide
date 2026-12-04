mod repo_data;

use std::path::Path;

const CHECKOUT: &str = env!("CARGO_MANIFEST_DIR");

#[test]
fn absent_data_directory_skips_without_loading() {
    let loaded = repo_data::load_from(Path::new("no-such-dir"), |_| -> Result<(), String> {
        panic!("nothing to load from")
    });

    assert_eq!(loaded, None);
}

#[test]
fn loaded_value_is_returned() {
    let loaded = repo_data::load_from(Path::new(CHECKOUT), |_| Ok::<_, String>(7));

    assert_eq!(loaded, Some(7));
}

#[test]
#[should_panic(expected = "broken dictionary")]
fn load_error_fails_the_test() {
    repo_data::load_from(Path::new(CHECKOUT), |_| Err::<(), _>("broken dictionary"));
}

#[test]
fn loader_receives_the_repository_data_directory() {
    let Some(dir) = repo_data::load(|dir| Ok::<_, String>(dir.to_path_buf())) else {
        return;
    };

    assert_eq!(dir, Path::new(CHECKOUT).join("espeak-ng-data"));
}
