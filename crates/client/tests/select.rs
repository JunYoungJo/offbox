//! Choosing the target for a path.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use offbox_client::config::{Config, Defaults};
use offbox_client::select::{SelectError, select, select_remote};

/// A configuration with one target per `(name, local root, remote root)`.
fn config(targets: &[(&str, &str, &str)]) -> Config {
    let mut text = String::new();
    for (name, local, remote) in targets {
        text.push_str(&format!(
            "[targets.{name}]\nconnect = [\"x\"]\n[[targets.{name}.mounts]]\nlocal = \"{local}\"\nremote = \"{remote}\"\n"
        ));
    }
    Config::parse(&text, &Defaults { ssh_program: "ssh".to_string() }).unwrap()
}

fn nested() -> Config {
    config(&[("a", "/w", "/ra"), ("b", "/w/deep", "/rb"), ("c", "/other", "/rc")])
}

fn paths(list: &[&str]) -> Vec<String> {
    list.iter().map(|path| (*path).to_string()).collect()
}

/// The chosen target's name and the remote path.
fn chosen(config: &Config, spellings: &[&str], target: Option<&str>) -> (String, String) {
    let selection = select(config, &paths(spellings), target).unwrap();
    (selection.target.name.clone(), selection.remote_path)
}

#[test]
fn a_path_under_a_local_root_selects_that_target() {
    assert_eq!(chosen(&nested(), &["/w/x"], None), ("a".to_string(), "/ra/x".to_string()));
    assert_eq!(chosen(&nested(), &["/other"], None), ("c".to_string(), "/rc".to_string()));
}

#[test]
fn the_deepest_root_wins_across_targets() {
    assert_eq!(chosen(&nested(), &["/w/deep/x"], None), ("b".to_string(), "/rb/x".to_string()));
}

#[test]
fn naming_a_target_restricts_the_choice_to_it() {
    assert_eq!(chosen(&nested(), &["/w/deep/x"], Some("a")), ("a".to_string(), "/ra/deep/x".to_string()));
}

#[test]
fn an_unknown_target_name_lists_the_known_ones() {
    let error = select(&nested(), &paths(&["/w"]), Some("zzz")).unwrap_err();
    assert_eq!(error, SelectError::UnknownTarget { name: "zzz".to_string(), known: paths(&["a", "b", "c"]) });
}

#[test]
fn a_path_outside_every_mount_lists_the_local_roots() {
    let error = select(&nested(), &paths(&["/nowhere", "/still/nowhere"]), None).unwrap_err();
    assert_eq!(
        error,
        SelectError::NotMounted { path: "/nowhere".to_string(), roots: paths(&["/w", "/w/deep", "/other"]) }
    );
    assert_eq!(
        error.to_string(),
        "'/nowhere' is not inside a mounted folder; the local roots are: /w, /w/deep, /other. \
         cd into one of them or pass -C <DIR>"
    );

    let restricted = select(&nested(), &paths(&["/w/x"]), Some("c")).unwrap_err();
    assert_eq!(restricted, SelectError::NotMounted { path: "/w/x".to_string(), roots: paths(&["/other"]) });
}

#[test]
fn spellings_are_tried_in_order_and_the_first_that_matches_decides() {
    assert_eq!(chosen(&nested(), &["/alias/x", "/w/x"], None), ("a".to_string(), "/ra/x".to_string()));
    assert_eq!(chosen(&nested(), &["/w/x", "/w/deep/x"], None), ("a".to_string(), "/ra/x".to_string()));
}

#[test]
fn the_same_root_in_two_targets_needs_a_target_name() {
    let shared = config(&[("d", "/s", "/r1"), ("e", "/s", "/r2")]);
    let error = select(&shared, &paths(&["/s/x"]), None).unwrap_err();
    assert_eq!(error, SelectError::Ambiguous { path: "/s/x".to_string(), targets: paths(&["d", "e"]) });
    assert_eq!(chosen(&shared, &["/s/x"], Some("e")), ("e".to_string(), "/r2/x".to_string()));
}

#[test]
fn a_remote_path_selects_its_target_and_becomes_a_local_path() {
    let config = nested();
    let (target, local) = select_remote(&config, "/rb/x", None).unwrap();
    assert_eq!((target.name.as_str(), local.as_str()), ("b", "/w/deep/x"));
}

#[test]
fn a_remote_path_outside_every_mount_lists_the_remote_roots() {
    let error = select_remote(&nested(), "/elsewhere", None).unwrap_err();
    assert_eq!(error, SelectError::NotMounted { path: "/elsewhere".to_string(), roots: paths(&["/ra", "/rb", "/rc"]) });
}

#[test]
fn the_same_remote_root_in_two_targets_needs_a_target_name() {
    let shared = config(&[("d", "/l1", "/r"), ("e", "/l2", "/r")]);
    let error = select_remote(&shared, "/r/x", None).unwrap_err();
    assert_eq!(error, SelectError::Ambiguous { path: "/r/x".to_string(), targets: paths(&["d", "e"]) });
    let (target, local) = select_remote(&shared, "/r/x", Some("e")).unwrap();
    assert_eq!((target.name.as_str(), local.as_str()), ("e", "/l2/x"));
}
