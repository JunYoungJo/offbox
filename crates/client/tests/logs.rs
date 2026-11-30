//! Log file names, locations and clean-up.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::time::{Duration, UNIX_EPOCH};

use offbox_client::logs::{create, file_name, log_dir, prune};

fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
    move |name| pairs.iter().find(|(key, _)| *key == name).map(|(_, value)| (*value).to_string())
}

#[test]
fn a_name_is_the_utc_time_and_the_process_id() {
    assert_eq!(file_name(UNIX_EPOCH, 1), "19700101-000000-1.log");
    assert_eq!(file_name(UNIX_EPOCH + Duration::from_secs(1_796_007_845), 123), "20261130-030405-123.log");
    assert_eq!(file_name(UNIX_EPOCH + Duration::from_secs(1_709_164_800), 9), "20240229-000000-9.log");
    assert_eq!(file_name(UNIX_EPOCH + Duration::from_secs(1_709_251_199), 9), "20240229-235959-9.log");
    assert_eq!(file_name(UNIX_EPOCH + Duration::from_secs(1_735_689_600), 9), "20250101-000000-9.log");
}

#[test]
fn the_folder_named_in_the_environment_wins() {
    let vars = [("OFFBOX_LOG_DIR", "/tmp/logs"), ("HOME", "/home/me")];
    for os in ["linux", "macos", "windows"] {
        assert_eq!(log_dir(env(&vars), os), Some(PathBuf::from("/tmp/logs")));
    }
}

#[test]
fn each_system_has_its_own_place_for_logs() {
    let home = [("HOME", "/home/me")];
    let state = PathBuf::from("/home/me").join(".local").join("state").join("offbox").join("logs");
    assert_eq!(log_dir(env(&home), "linux"), Some(state.clone()));
    assert_eq!(log_dir(env(&home), "freebsd"), Some(state));

    let xdg = [("XDG_STATE_HOME", "/state"), ("HOME", "/home/me")];
    assert_eq!(log_dir(env(&xdg), "linux"), Some(PathBuf::from("/state").join("offbox").join("logs")));

    let mac = PathBuf::from("/home/me").join("Library").join("Logs").join("offbox");
    assert_eq!(log_dir(env(&home), "macos"), Some(mac));

    let windows = [("LOCALAPPDATA", r"C:\Users\me\AppData\Local")];
    let expected = PathBuf::from(r"C:\Users\me\AppData\Local").join("offbox").join("logs");
    assert_eq!(log_dir(env(&windows), "windows"), Some(expected));
}

#[test]
fn without_a_home_there_is_no_place_for_logs() {
    assert_eq!(log_dir(env(&[]), "linux"), None);
    assert_eq!(log_dir(env(&[]), "macos"), None);
    assert_eq!(log_dir(env(&[]), "windows"), None);
}

#[test]
fn creating_a_log_makes_the_folder_and_a_file_named_for_now() {
    let dir = tempfile::tempdir().unwrap();
    let logs = dir.path().join("nested").join("logs");
    let (_file, path) = create(&logs).unwrap();
    assert!(path.is_file());
    assert_eq!(path.parent().unwrap(), logs);
    let name = path.file_name().unwrap().to_string_lossy().into_owned();
    assert!(name.ends_with(&format!("-{}.log", std::process::id())), "{name}");
    assert_eq!(name.len(), "20261130-030405-".len() + format!("{}.log", std::process::id()).len());
}

#[test]
fn pruning_removes_the_oldest_logs_and_nothing_else() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["20260101-000000-1.log", "20260102-000000-1.log", "20260103-000000-1.log", "notes.txt"] {
        std::fs::write(dir.path().join(name), "x").unwrap();
    }
    prune(dir.path(), 2);
    let mut left: Vec<String> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    assert_eq!(left, ["20260102-000000-1.log", "20260103-000000-1.log", "notes.txt"]);
}

#[test]
fn pruning_a_folder_that_does_not_exist_does_nothing() {
    let dir = tempfile::tempdir().unwrap();
    prune(&dir.path().join("missing"), 2);
}
