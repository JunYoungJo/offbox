//! Rewriting output that arrives in chunks, and properties of the rewriting rules.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use offbox_pathmap::{Direction, Mount, MountTable, Rewriter, StreamRewriter};
use proptest::prelude::*;

fn windows_table() -> MountTable {
    MountTable::new(vec![Mount::new(r"Z:\", r"D:\src").unwrap(), Mount::new(r"Y:\", r"D:\build").unwrap()]).unwrap()
}

fn output_rewriter() -> Arc<Rewriter> {
    Arc::new(Rewriter::new(&windows_table(), Direction::RemoteToLocal))
}

#[test]
fn a_path_split_across_chunks_is_still_rewritten() {
    let mut stream = StreamRewriter::new(Some(output_rewriter()));
    let mut out = Vec::new();
    stream.push(b"err D:\\sr", &mut out);
    stream.push(b"c\\a.cpp\n", &mut out);
    assert_eq!(out, b"err Z:\\a.cpp\n");
}

#[test]
fn text_is_held_until_its_segment_ends() {
    let mut stream = StreamRewriter::new(Some(output_rewriter()));
    let mut out = Vec::new();
    stream.push(b"partial", &mut out);
    assert!(out.is_empty());
    stream.finish(&mut out);
    assert_eq!(out, b"partial");
}

#[test]
fn finishing_rewrites_the_unterminated_tail() {
    let mut stream = StreamRewriter::new(Some(output_rewriter()));
    let mut out = Vec::new();
    stream.push(b"ok\nlast D:\\build\\x", &mut out);
    assert_eq!(out, b"ok\n");
    stream.finish(&mut out);
    assert_eq!(out, b"ok\nlast Y:\\x");
}

#[test]
fn carriage_returns_end_segments_and_are_kept() {
    let mut stream = StreamRewriter::new(Some(output_rewriter()));
    let mut out = Vec::new();
    stream.push(b"10%\r20%\rdone\r\n", &mut out);
    assert_eq!(out, b"10%\r20%\rdone\r\n");
}

#[test]
fn without_a_rewriter_bytes_pass_straight_through() {
    let mut stream = StreamRewriter::new(None);
    let mut out = Vec::new();
    stream.push(b"D:\\src no newline", &mut out);
    assert_eq!(out, b"D:\\src no newline");
}

#[test]
fn a_very_long_unterminated_segment_is_not_held_forever() {
    let mut stream = StreamRewriter::new(Some(output_rewriter()));
    let mut out = Vec::new();
    stream.push(&vec![b'a'; 70_000], &mut out);
    assert_eq!(out.len(), 70_000);
}

fn fragment() -> impl Strategy<Value = &'static str> {
    prop::sample::select(vec![
        r"D:\src",
        r"D:\build",
        "d:/src",
        r"\",
        "/",
        "proj",
        "a.cpp",
        " ",
        "\n",
        "\r",
        ":",
        "(12)",
        "한",
        "\"",
        "X",
        ".",
        "-",
    ])
}

proptest! {
    #[test]
    fn chunking_does_not_change_the_result(
        fragments in prop::collection::vec(fragment(), 0..40),
        cuts in prop::collection::vec(any::<prop::sample::Index>(), 0..6),
    ) {
        let text = fragments.concat().into_bytes();
        let rewriter = output_rewriter();
        let whole = rewriter.rewrite(&text).into_owned();

        let mut positions: Vec<usize> = cuts.iter().map(|cut| cut.index(text.len() + 1)).collect();
        positions.sort_unstable();
        let mut stream = StreamRewriter::new(Some(rewriter));
        let mut out = Vec::new();
        let mut start = 0;
        for position in positions {
            stream.push(&text[start..position], &mut out);
            start = position;
        }
        stream.push(&text[start..], &mut out);
        stream.finish(&mut out);
        prop_assert_eq!(out, whole);
    }

    #[test]
    fn text_without_a_drive_colon_is_unchanged(bytes in prop::collection::vec(any::<u8>(), 0..200)) {
        let text: Vec<u8> = bytes.into_iter().filter(|byte| *byte != b':').collect();
        let rewriter = output_rewriter();
        let rewritten = rewriter.rewrite(&text).into_owned();
        prop_assert_eq!(rewritten, text);
    }

    #[test]
    fn a_local_path_survives_a_round_trip(components in prop::collection::vec("[A-Za-z0-9_]{1,8}", 0..5)) {
        let table = MountTable::new(vec![Mount::new("/Volumes/src", r"D:\src").unwrap()]).unwrap();
        let mut local = String::from("/Volumes/src");
        for component in &components {
            local.push('/');
            local.push_str(component);
        }
        let remote = table.to_remote(&local).unwrap().path;
        prop_assert_eq!(table.to_local(&remote).unwrap().path, local);
    }
}
