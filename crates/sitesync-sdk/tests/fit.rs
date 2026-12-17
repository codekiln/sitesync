//! The build-fit check: a copy's build against the limits and path rule
//! its adapter's `describe` reports. Each test name says what a build or a
//! page tries and what must happen.

use sitesync_sdk::fit::{MAX_ATTRIBUTE, extension, links, problems};
use sitesync_sdk::protocol::{Answer, Describe, Op, read_answer};
use std::fs;
use std::path::{Path, PathBuf};

fn described(extra: &str) -> Describe {
    let line = format!(
        r#"{{"ok":true,"versions":[1],"publish":"files","access":["write"],"agent":false{extra}}}"#
    );
    match read_answer(Op::Describe, format!("{line}\n").as_bytes()).unwrap() {
        Answer::Describe(d) => d,
        _ => panic!(),
    }
}

fn exact() -> Describe {
    described(r#","paths":"exact""#)
}

/// A fresh build folder holding `files`, each path with its contents.
fn build(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("fit")
        .join(name);
    let _ = fs::remove_dir_all(&root);
    for (rel, body) in files {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, body).unwrap();
    }
    fs::create_dir_all(&root).unwrap();
    root
}

fn one(dir: &Path, d: &Describe) -> String {
    let p = problems(dir, d).unwrap();
    assert_eq!(p.len(), 1, "{p:?}");
    p.into_iter().next().unwrap()
}

#[test]
fn a_build_within_every_limit_passes() {
    let dir = build(
        "within",
        &[
            (
                "index.html",
                r##"<a href="notes/">n</a><a href="b.html#x">b</a><script src="app.js"></script>"##,
            ),
            (
                "b.html",
                r#"<a href="index.html">home</a><img src="img/a%20b.png">"#,
            ),
            (
                "notes/index.html",
                r#"<a href="../b.html?q=1">b</a><a href="./">self</a><a href="..">up</a>"#,
            ),
            ("app.js", "1"),
            ("img/a b.png", "x"),
        ],
    );
    let d = described(
        r#","limits":{"files":5,"bytes":1000,"file_bytes":200,"types":["html","js","png"]},"paths":"exact""#,
    );
    assert_eq!(problems(&dir, &d).unwrap(), Vec::<String>::new());
}

#[test]
fn an_adapter_that_reports_nothing_reads_no_build() {
    // The folder does not exist; with nothing to check, nothing is read.
    let d = described("");
    assert!(
        problems(Path::new("/nonexistent/sitesync-fit"), &d)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn too_many_files_for_one_copy_is_refused_with_the_count_and_the_limit() {
    let files: Vec<(String, &str)> = (0..6).map(|i| (format!("f{i}.js"), "1")).collect();
    let refs: Vec<(&str, &str)> = files.iter().map(|(a, b)| (a.as_str(), *b)).collect();
    let dir = build("too-many", &refs);
    let p = one(&dir, &described(r#","limits":{"files":5}"#));
    assert_eq!(p, "the build holds 6 files where its host takes 5");
}

#[test]
fn a_build_larger_than_the_copy_limit_is_refused() {
    let dir = build("too-big", &[("a.js", "12345"), ("b.js", "12345")]);
    let p = one(&dir, &described(r#","limits":{"bytes":9}"#));
    assert_eq!(p, "the build holds 10 bytes where its host takes 9");
}

#[test]
fn a_file_larger_than_the_host_takes_is_named_with_its_size_and_the_limit() {
    let dir = build("big-file", &[("video.mp4", "0123456789"), ("a.js", "1")]);
    let p = one(&dir, &described(r#","limits":{"file_bytes":5}"#));
    assert_eq!(
        p,
        "files larger than the 5 bytes its host takes in one file: video.mp4 (10 bytes)"
    );
}

#[test]
fn an_unserved_type_is_named_with_its_type() {
    let dir = build(
        "unserved",
        &[("index.html", ""), ("media/talk.vtt", ""), ("LICENSE", "")],
    );
    let p = one(&dir, &described(r#","limits":{"types":["html"]}"#));
    assert_eq!(
        p,
        "files of a type its host does not serve: LICENSE (no type), media/talk.vtt (.vtt)"
    );
}

#[test]
fn many_files_breaking_one_limit_name_twenty_and_count_the_rest() {
    let files: Vec<(String, &str)> = (0..300).map(|i| (format!("t{i:03}.vtt"), "")).collect();
    let refs: Vec<(&str, &str)> = files.iter().map(|(a, b)| (a.as_str(), *b)).collect();
    let dir = build("many-unserved", &refs);
    let p = one(&dir, &described(r#","limits":{"types":["html"]}"#));
    assert!(p.contains("t019.vtt (.vtt), and 280 more"), "{p}");
    assert!(!p.contains("t020.vtt"), "{p}");
}

#[test]
fn a_link_without_its_extension_is_refused_on_an_exact_path_host() {
    let dir = build(
        "no-extension",
        &[
            ("notes/a.html", r#"<a href="b">b</a>"#),
            ("notes/b.html", ""),
        ],
    );
    let p = one(&dir, &exact());
    assert!(p.contains(r#"notes/a.html links to "b""#), "{p}");
    assert!(p.contains("with .html"), "{p}");
}

#[test]
fn a_folder_link_without_its_slash_is_refused() {
    let dir = build(
        "no-slash",
        &[
            ("index.html", r#"<a href=notes>n</a>"#),
            ("notes/index.html", ""),
        ],
    );
    let p = one(&dir, &exact());
    assert!(p.contains(r#"index.html links to "notes""#), "{p}");
    assert!(p.contains("closing slash"), "{p}");
}

#[test]
fn a_root_relative_link_is_refused() {
    let dir = build(
        "root-relative",
        &[
            ("index.html", r#"<a href="/notes/b.html">b</a>"#),
            ("notes/b.html", ""),
        ],
    );
    let p = one(&dir, &exact());
    assert!(p.contains(r#""/notes/b.html" (root-relative"#), "{p}");
}

#[test]
fn a_link_that_climbs_out_of_the_build_is_broken_and_reads_nothing_outside() {
    let dir = build(
        "climbs",
        &[(
            "index.html",
            r#"<a href="../../etc/passwd">x</a><img src="%2e%2e/x.png">"#,
        )],
    );
    let p = one(&dir, &exact());
    assert!(
        p.contains(r#""../../etc/passwd" (climbs out of the build)"#),
        "{p}"
    );
    assert!(
        p.contains(r#""%2e%2e/x.png" (climbs out of the build)"#),
        "{p}"
    );
}

#[test]
fn links_to_other_sites_anchors_and_schemes_are_not_checked() {
    let dir = build(
        "skipped",
        &[(
            "index.html",
            r##"<a href="https://example.com/x">a</a><a href="mailto:someone@example.com">m</a>
<a href="//example.com/x">p</a><a href="#top">t</a><img src="data:image/png;base64,AAAA">
<a href=" HTTPS://example.com ">u</a><a href="?page=2">q</a><a href="">self</a>"##,
        )],
    );
    assert!(problems(&dir, &exact()).unwrap().is_empty());
}

#[test]
fn a_backslash_address_counts_as_a_slash() {
    // Browsers read `\\host` as `//host` and `\x.html` as `/x.html`.
    let dir = build(
        "backslash",
        &[
            (
                "index.html",
                r#"<a href="\\example.com\x">a</a><a href="\x.html">b</a>"#,
            ),
            ("x.html", ""),
        ],
    );
    let p = one(&dir, &exact());
    assert!(p.contains("root-relative"), "{p}");
    assert!(!p.contains("example.com"), "{p}");
}

#[test]
fn the_same_build_on_a_pretty_path_host_checks_no_link() {
    let dir = build(
        "pretty",
        &[
            ("notes/a.html", r#"<a href="b">b</a><a href="/x">x</a>"#),
            ("notes/b.html", ""),
        ],
    );
    assert!(
        problems(&dir, &described(r#","paths":"pretty""#))
            .unwrap()
            .is_empty()
    );
    assert!(problems(&dir, &described("")).unwrap().is_empty());
}

#[test]
fn an_attribute_over_8192_bytes_stops_the_check_with_an_error_naming_the_file() {
    let long = "a".repeat(100_000);
    let dir = build(
        "long-attribute",
        &[("page.html", &format!(r#"<a href="{long}">x</a>"#))],
    );
    let e = problems(&dir, &exact()).unwrap_err();
    assert!(e.starts_with("page.html: "), "{e}");
    assert!(e.contains(&MAX_ATTRIBUTE.to_string()), "{e}");
    // One byte at the limit is read.
    let at = "a".repeat(MAX_ATTRIBUTE);
    assert_eq!(
        links(format!("<a href='{at}'>").as_bytes()).unwrap(),
        vec![at]
    );
}

#[test]
fn links_in_comments_scripts_and_styles_and_text_are_not_read() {
    let html = br#"<!-- <a href="c"> --><p>href="t"</p><script>x = '<a href="s">'</script>
<style>a[href="y"]{}</style><SCRIPT SRC="app.js"></SCRIPT><a HREF = 'k'>"#;
    assert_eq!(
        links(html).unwrap(),
        vec!["app.js".to_string(), "k".to_string()]
    );
}

#[test]
fn only_the_named_character_references_are_decoded() {
    let html = br#"<a href="a.html?x=1&amp;y=&quot;&#39;&#x41;&#66;&lt;">"#;
    assert_eq!(
        links(html).unwrap(),
        vec![r#"a.html?x=1&y="'AB&lt;"#.to_string()]
    );
}

#[test]
fn an_unclosed_tag_or_quote_ends_the_scan_without_a_panic() {
    for html in [
        &b"<a href=\"x"[..],
        b"<a href=",
        b"<a href",
        b"<",
        b"<!--",
        b"<script>",
        b"<a href='\xff\xfe'>",
    ] {
        let _ = links(html).unwrap();
    }
}

#[test]
fn a_type_is_the_text_after_the_last_dot_of_the_name() {
    assert_eq!(extension("a/b.tar.gz"), "gz");
    assert_eq!(extension(".nojekyll"), "");
    assert_eq!(extension("v1.2/LICENSE"), "");
    assert_eq!(extension("index.html"), "html");
}
