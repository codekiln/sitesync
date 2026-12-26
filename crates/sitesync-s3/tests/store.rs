//! `sitesync-s3` against a fake transport: settings, requests, pagination,
//! file handling and what an error may say. Every bucket, key and object
//! here is made up.

mod common;
use common::*;
use sitesync_s3::curl::Outcome;
use sitesync_s3::handle;
use std::fs;
use std::os::unix::fs::symlink;

const PHOTO: &[u8] = b"made-up photo bytes";
const SHEET: &[u8] = b"%PDF-1.7 made-up sheet";

fn photo() -> String {
    name_for(PHOTO, "png")
}

fn sheet() -> String {
    name_for(SHEET, "pdf")
}

// Settings are checked before any connection.

#[test]
fn describe_needs_no_settings() {
    let mut t = Fake::unused();
    let lines = handle(r#"{"v":1,"op":"describe"}"#, &Default::default(), &mut t);
    assert_eq!(lines, [r#"{"ok":true,"versions":[1]}"#]);
}

#[test]
fn missing_key_starts_no_curl() {
    for name in [
        "SITESYNC_S3_SECRET_ACCESS_KEY",
        "SITESYNC_S3_ACCESS_KEY_ID",
        "SITESYNC_S3_ENDPOINT",
        "SITESYNC_S3_REGION",
        "SITESYNC_S3_BUCKET",
    ] {
        let mut t = Fake::unused();
        let lines = handle(
            &req("stat", &names(&[&photo()])),
            &env_with(name, None),
            &mut t,
        );
        assert_refused(&lines);
        assert!(last(&lines).contains(name), "{name}: {lines:?}");
    }
}

#[test]
fn plain_http_endpoint_is_refused() {
    for endpoint in [
        "http://storage.example.test",
        "ftp://storage.example.test",
        "storage.example.test",
        "https://user@storage.example.test",
        "https://storage.example.test/bucket",
        "https://storage.example.test?x=1",
        "https://storage.example.test#top",
        "https://storage.example.test:0",
        "https://Storage.Example.test",
        "https://-storage.example.test",
    ] {
        let mut t = Fake::unused();
        let lines = handle(
            &req("list", ""),
            &env_with("SITESYNC_S3_ENDPOINT", Some(endpoint)),
            &mut t,
        );
        assert_refused(&lines);
        assert!(
            !last(&lines).contains(endpoint),
            "{endpoint}: value repeated"
        );
    }
}

#[test]
fn endpoint_with_a_port_is_accepted() {
    let mut t = Fake::new(|_| {
        reply(
            200,
            "<ListBucketResult><IsTruncated>false</IsTruncated></ListBucketResult>",
        )
    });
    let lines = handle(
        &req("list", ""),
        &env_with(
            "SITESYNC_S3_ENDPOINT",
            Some("https://storage.example.test:9000/"),
        ),
        &mut t,
    );
    assert_eq!(last(&lines), r#"{"ok":true}"#);
    assert!(
        t.calls[0]
            .url()
            .starts_with("https://storage.example.test:9000/example-recipes-media?")
    );
}

#[test]
fn bucket_shaped_like_an_option_is_refused() {
    for bucket in [
        "--config /tmp/x",
        "-K",
        "a/b",
        "../other",
        ".hidden",
        "a b",
        "x\ny",
    ] {
        let mut t = Fake::unused();
        let lines = handle(
            &req("list", ""),
            &env_with("SITESYNC_S3_BUCKET", Some(bucket)),
            &mut t,
        );
        assert_refused(&lines);
    }
}

#[test]
fn region_shaped_like_an_option_is_refused() {
    for region in ["--location", "us:east", "us east", ""] {
        let mut t = Fake::unused();
        let lines = handle(
            &req("list", ""),
            &env_with("SITESYNC_S3_REGION", Some(region)),
            &mut t,
        );
        assert_refused(&lines);
    }
}

#[test]
fn prefix_that_leaves_its_folder_is_refused() {
    for prefix in [
        "../other/",
        "a/../b/",
        "/abs/",
        "a//",
        "recipes",
        "",
        "a b/",
        "./",
    ] {
        let mut t = Fake::unused();
        let lines = handle(
            &req("list", ""),
            &env_with("SITESYNC_S3_PREFIX", Some(prefix)),
            &mut t,
        );
        assert_refused(&lines);
    }
}

#[test]
fn key_that_could_add_a_curl_option_is_refused() {
    for (name, value) in [
        (
            "SITESYNC_S3_SECRET_ACCESS_KEY",
            "abc\nurl = \"https://other.example.test\"",
        ),
        ("SITESYNC_S3_SECRET_ACCESS_KEY", "has space"),
        ("SITESYNC_S3_ACCESS_KEY_ID", "id:with-colon"),
        ("SITESYNC_S3_ACCESS_KEY_ID", "id\r"),
    ] {
        let mut t = Fake::unused();
        let lines = handle(&req("list", ""), &env_with(name, Some(value)), &mut t);
        assert_refused(&lines);
        assert!(last(&lines).contains(name));
        assert!(!last(&lines).contains(value));
    }
}

// The key stays out of sight.

#[test]
fn key_is_in_no_argument() {
    let dir = temp("put-args");
    fs::write(dir.join(photo()), PHOTO).unwrap();
    let mut t = Fake::new(|_| reply(200, ""));
    let lines = handle(
        &req(
            "put",
            &format!(r#""dir":"{}",{}"#, dir.display(), names(&[&photo()])),
        ),
        &env(),
        &mut t,
    );
    assert_eq!(last(&lines), r#"{"ok":true,"stored":1}"#);
    let call = &t.calls[0];
    for a in &call.args {
        assert!(!a.contains(KEY_ID) && !a.contains(SECRET), "argument {a:?}");
    }
    assert_eq!(call.args[0], "-q", "a .curlrc must not be read");
    assert_eq!(call.value("--config"), Some("-"));
    assert_eq!(call.stdin, format!("user = \"{KEY_ID}:{SECRET}\"\n"));
}

#[test]
fn quote_in_a_secret_is_escaped_for_curl() {
    let secret = r#"ab"c\d"#;
    let mut t = Fake::new(|_| {
        reply(
            200,
            "<ListBucketResult><IsTruncated>false</IsTruncated></ListBucketResult>",
        )
    });
    handle(
        &req("list", ""),
        &env_with("SITESYNC_S3_SECRET_ACCESS_KEY", Some(secret)),
        &mut t,
    );
    assert_eq!(
        t.calls[0].stdin,
        format!("user = \"{KEY_ID}:ab\\\"c\\\\d\"\n")
    );
}

#[test]
fn storage_error_repeating_headers_leaks_no_key() {
    let body = format!(
        "<Error><Code>SignatureDoesNotMatch</Code><CanonicalRequest>GET /\nAuthorization: AWS4-HMAC-SHA256 Credential={KEY_ID}/x</CanonicalRequest><Secret>{SECRET}</Secret></Error>"
    );
    for op in ["stat", "list", "get"] {
        let dir = temp("leak");
        let rest = match op {
            "stat" => names(&[&photo()]),
            "list" => String::new(),
            _ => format!(r#""dir":"{}",{}"#, dir.display(), names(&[&photo()])),
        };
        let b = body.clone();
        let mut t = Fake::new(move |c| {
            if let Some(out) = c.value("--output") {
                fs::write(out, &b).unwrap();
                return reply(403, "");
            }
            reply(403, &b)
        });
        let lines = handle(&req(op, &rest), &env(), &mut t);
        assert_refused(&lines);
        assert_no_key(&lines.join("\n"));
        assert!(!last(&lines).contains("SignatureDoesNotMatch"), "{lines:?}");
        assert!(last(&lines).contains("403"));
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0, "{op} left a file");
    }
}

#[test]
fn denied_put_repeats_no_response_body() {
    let dir = temp("denied");
    fs::write(dir.join(photo()), PHOTO).unwrap();
    let mut t = Fake::new(|_| {
        reply(
            403,
            "<?xml version=\"1.0\"?><Error><Code>AccessDenied</Code><Message>not entitled</Message></Error>",
        )
    });
    let lines = handle(
        &req(
            "put",
            &format!(r#""dir":"{}",{}"#, dir.display(), names(&[&photo()])),
        ),
        &env(),
        &mut t,
    );
    assert_eq!(
        lines,
        [format!(
            r#"{{"error":"put {}: the store answered HTTP 403","ok":false}}"#,
            photo()
        )]
    );
}

#[test]
fn curl_failure_names_only_its_exit_status() {
    let mut t = Fake::new(|_| Outcome {
        exit: Some(6),
        stdout: b"Could not resolve host: storage.example.test\n000".to_vec(),
    });
    let lines = handle(&req("stat", &names(&[&photo()])), &env(), &mut t);
    assert_eq!(
        lines,
        [format!(
            r#"{{"error":"stat {}: curl stopped with exit status 6","ok":false}}"#,
            photo()
        )]
    );
}

// The program connects only to the configured endpoint.

#[test]
fn redirect_to_another_host_is_not_followed() {
    let mut t = Fake::new(|_| {
        reply(
            301,
            "<Error><Endpoint>other.example.test</Endpoint></Error>",
        )
    });
    let lines = handle(&req("stat", &names(&[&photo()])), &env(), &mut t);
    assert_refused(&lines);
    assert!(last(&lines).contains("HTTP 301"));
    assert!(!last(&lines).contains("other.example.test"));
    assert_eq!(
        t.calls.len(),
        1,
        "a redirect must not be followed by a second run"
    );
    let c = &t.calls[0];
    assert!(!c.has("-L") && !c.has("--location") && !c.has("--location-trusted"));
    assert_eq!(c.value("--max-redirs"), Some("0"));
    assert_eq!(c.value("--proto"), Some("=https"));
    assert_eq!(c.value("--proto-redir"), Some("=https"));
    assert_eq!(
        c.value("--noproxy"),
        Some("*"),
        "no proxy may stand between"
    );
}

#[test]
fn every_request_goes_to_the_configured_host_bucket_and_prefix() {
    let dir = temp("scope");
    fs::write(dir.join(photo()), PHOTO).unwrap();
    let get_dir = temp("scope-get");
    let list = "<ListBucketResult><IsTruncated>false</IsTruncated></ListBucketResult>";
    let mut t = Fake::new(move |c| {
        if c.value("--output").is_some() {
            return reply(404, "");
        }
        reply(200, if c.url().contains('?') { list } else { "" })
    });
    let e = env();
    handle(&req("stat", &names(&[&photo()])), &e, &mut t);
    handle(&req("list", ""), &e, &mut t);
    handle(
        &req(
            "put",
            &format!(r#""dir":"{}",{}"#, dir.display(), names(&[&photo()])),
        ),
        &e,
        &mut t,
    );
    handle(
        &req(
            "get",
            &format!(r#""dir":"{}",{}"#, get_dir.display(), names(&[&photo()])),
        ),
        &e,
        &mut t,
    );
    assert_eq!(t.calls.len(), 4);
    let object = format!("https://{HOST}/{BUCKET}/recipes/{}", photo());
    assert_eq!(t.calls[0].url(), object);
    assert_eq!(
        t.calls[1].url(),
        format!("https://{HOST}/{BUCKET}?list-type=2&max-keys=1000&prefix=recipes%2F")
    );
    assert_eq!(t.calls[2].url(), object);
    assert_eq!(t.calls[3].url(), object);
    for c in &t.calls {
        assert_eq!(c.value("--aws-sigv4"), Some("aws:amz:us-test-001:s3"));
        assert_eq!(c.args.iter().filter(|a| *a == "--url").count(), 1);
    }
}

#[test]
fn configured_prefix_replaces_the_site_name() {
    let mut t = Fake::new(|_| reply(404, ""));
    handle(
        &req("stat", &names(&[&photo()])),
        &env_with("SITESYNC_S3_PREFIX", Some("media/recipes/")),
        &mut t,
    );
    assert_eq!(
        t.calls[0].url(),
        format!("https://{HOST}/{BUCKET}/media/recipes/{}", photo())
    );
}

// Requests are checked before any connection.

#[test]
fn name_shaped_like_a_path_starts_no_curl() {
    let hash = "a".repeat(64);
    for name in [
        format!("../other-site/{hash}.png"),
        format!("{hash}.png/../x"),
        format!("{hash}.svg"),
        format!("{}.png", "A".repeat(64)),
        format!("{hash}.PNG"),
        "readme.txt".to_string(),
        hash.clone(),
    ] {
        for op in ["stat", "put", "get"] {
            let mut t = Fake::unused();
            let rest = if op == "stat" {
                names(&[&name])
            } else {
                format!(r#""dir":"/nowhere",{}"#, names(&[&name]))
            };
            let lines = handle(&req(op, &rest), &env(), &mut t);
            assert_refused(&lines);
        }
    }
}

#[test]
fn unknown_request_key_is_refused() {
    let mut t = Fake::unused();
    let lines = handle(
        &req(
            "stat",
            &format!(
                r#"{},"url":"https://other.example.test""#,
                names(&[&photo()])
            ),
        ),
        &env(),
        &mut t,
    );
    assert_refused(&lines);
    let lines = handle(
        r#"{"v":1,"op":"delete","site":"recipes","store":"photos"}"#,
        &env(),
        &mut t,
    );
    assert_refused(&lines);
    let lines = handle(r#"{"v":2,"op":"describe"}"#, &env(), &mut t);
    assert_refused(&lines);
}

#[test]
fn more_than_1000_names_is_refused() {
    let many: Vec<String> = (0..1001).map(|i| format!("{i:064x}.png")).collect();
    let refs: Vec<&str> = many.iter().map(String::as_str).collect();
    let mut t = Fake::unused();
    assert_refused(&handle(&req("stat", &names(&refs)), &env(), &mut t));
}

#[test]
fn repeated_name_is_refused() {
    let mut t = Fake::unused();
    assert_refused(&handle(
        &req("stat", &names(&[&photo(), &photo()])),
        &env(),
        &mut t,
    ));
}

#[test]
fn site_or_store_that_is_not_a_name_is_refused() {
    let mut t = Fake::unused();
    for line in [
        r#"{"v":1,"op":"list","site":"../x","store":"photos"}"#,
        r#"{"v":1,"op":"list","site":"recipes","store":"Photos"}"#,
        r#"{"v":1,"op":"list","site":"recipes"}"#,
    ] {
        assert_refused(&handle(line, &env(), &mut t));
    }
}

#[test]
fn relative_dir_is_refused() {
    let mut t = Fake::unused();
    assert_refused(&handle(
        &req("get", &format!(r#""dir":"media",{}"#, names(&[&photo()]))),
        &env(),
        &mut t,
    ));
}

// Stat.

#[test]
fn stat_answers_only_the_names_the_store_holds() {
    let held = photo();
    let h = held.clone();
    let mut t = Fake::new(move |c| {
        if c.url().ends_with(&h) {
            reply(200, "HTTP/1.1 200 OK\r\nContent-Length: 19\r\n\r\n")
        } else {
            reply(404, "HTTP/1.1 404 Not Found\r\n\r\n")
        }
    });
    let lines = handle(&req("stat", &names(&[&held, &sheet()])), &env(), &mut t);
    assert_eq!(
        lines,
        [
            format!(r#"{{"object":{{"name":"{held}"}}}}"#),
            r#"{"ok":true}"#.to_string()
        ]
    );
    assert!(t.calls.iter().all(|c| c.has("--head")));
}

#[test]
fn stat_with_no_status_is_refused() {
    let mut t = Fake::new(|_| Outcome {
        exit: Some(0),
        stdout: b"no status".to_vec(),
    });
    assert_refused(&handle(&req("stat", &names(&[&photo()])), &env(), &mut t));
}

// List and its pages.

fn page(keys: &[&str], next: Option<&str>) -> String {
    let mut body = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<ListBucketResult xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\"><Name>example-recipes-media</Name><Prefix>recipes/</Prefix>",
    );
    for k in keys {
        body.push_str(&format!(
            "<Contents><Key>{k}</Key><Size>19</Size><ETag>&quot;x&quot;</ETag></Contents>"
        ));
    }
    match next {
        Some(n) => body.push_str(&format!(
            "<IsTruncated>true</IsTruncated><NextContinuationToken>{n}</NextContinuationToken>"
        )),
        None => body.push_str("<IsTruncated>false</IsTruncated>"),
    }
    body.push_str("</ListBucketResult>");
    body
}

#[test]
fn list_follows_the_continuation_token_page_by_page() {
    let a = photo();
    let b = sheet();
    let (pa, pb) = (format!("recipes/{a}"), format!("recipes/{b}"));
    let mut t = Fake::new(move |c| {
        let url = c.url();
        if !url.contains("continuation-token") {
            reply(200, &page(&[&pa], Some("1/abc+&amp;def=")))
        } else {
            assert!(
                url.contains("continuation-token=1%2Fabc%2B%26def%3D&list-type=2"),
                "{url}"
            );
            reply(200, &page(&[&pb], None))
        }
    });
    let first = handle(&req("list", r#""cursor":null"#), &env(), &mut t);
    assert_eq!(
        first,
        [
            format!(r#"{{"object":{{"name":"{a}"}}}}"#),
            r#"{"cursor":"1/abc+\u0026def=","ok":true}"#.to_string()
        ]
    );
    let second = handle(&req("list", r#""cursor":"1/abc+&def=""#), &env(), &mut t);
    assert_eq!(
        second,
        [
            format!(r#"{{"object":{{"name":"{b}"}}}}"#),
            r#"{"ok":true}"#.to_string()
        ]
    );
}

#[test]
fn foreign_object_under_the_prefix_is_not_listed() {
    let a = photo();
    let keys = [
        "recipes/readme.txt".to_string(),
        format!("recipes/{a}"),
        format!("recipes/old/{a}"),
        format!("recipesx/{a}"),
        format!("other-site/{a}"),
        format!("recipes/{}.svg", "b".repeat(64)),
        format!("recipes/{a}.bak"),
    ];
    let refs: Vec<&str> = keys.iter().map(String::as_str).collect();
    let body = page(&refs, None);
    let mut t = Fake::new(move |_| reply(200, &body));
    let lines = handle(&req("list", ""), &env(), &mut t);
    assert_eq!(
        lines,
        [
            format!(r#"{{"object":{{"name":"{a}"}}}}"#),
            r#"{"ok":true}"#.to_string()
        ]
    );
}

#[test]
fn truncated_page_without_a_token_is_refused() {
    let body = page(&[], None).replace(
        "<IsTruncated>false</IsTruncated>",
        "<IsTruncated>true</IsTruncated>",
    );
    let mut t = Fake::new(move |_| reply(200, &body));
    let lines = handle(&req("list", ""), &env(), &mut t);
    assert_refused(&lines);
}

#[test]
fn store_repeating_the_cursor_is_refused() {
    let mut t = Fake::new(|_| reply(200, &page(&[], Some("same"))));
    let lines = handle(&req("list", r#""cursor":"same""#), &env(), &mut t);
    assert_refused(&lines);
}

#[test]
fn answer_that_is_not_a_list_page_is_refused() {
    let mut t = Fake::new(|_| reply(200, "<html>a captive portal</html>"));
    let lines = handle(&req("list", ""), &env(), &mut t);
    assert_refused(&lines);
    assert!(!last(&lines).contains("captive"));
}

#[test]
fn cursor_that_is_not_printable_is_refused() {
    let mut t = Fake::unused();
    assert_refused(&handle(&req("list", r#""cursor":"a b""#), &env(), &mut t));
    assert_refused(&handle(&req("list", r#""cursor":"""#), &env(), &mut t));
    let long = "c".repeat(4097);
    assert_refused(&handle(
        &req("list", &format!(r#""cursor":"{long}""#)),
        &env(),
        &mut t,
    ));
}

// Put.

#[test]
fn refused_upload_is_not_counted_as_stored() {
    let dir = temp("one-refused");
    fs::write(dir.join(photo()), PHOTO).unwrap();
    fs::write(dir.join(sheet()), SHEET).unwrap();
    let s = sheet();
    let mut t = Fake::new(move |c| reply(if c.url().ends_with(&s) { 500 } else { 200 }, ""));
    let lines = handle(
        &req(
            "put",
            &format!(
                r#""dir":"{}",{}"#,
                dir.display(),
                names(&[&photo(), &sheet()])
            ),
        ),
        &env(),
        &mut t,
    );
    assert_eq!(lines.len(), 1);
    assert_refused(&lines);
    assert!(!last(&lines).contains("stored"));
    assert!(last(&lines).contains(&sheet()) && last(&lines).contains("HTTP 500"));
}

#[test]
fn put_sends_each_file_from_the_folder() {
    let dir = temp("put-two");
    fs::write(dir.join(photo()), PHOTO).unwrap();
    fs::write(dir.join(sheet()), SHEET).unwrap();
    let mut t = Fake::new(|_| reply(200, ""));
    let lines = handle(
        &req(
            "put",
            &format!(
                r#""dir":"{}",{}"#,
                dir.display(),
                names(&[&photo(), &sheet()])
            ),
        ),
        &env(),
        &mut t,
    );
    assert_eq!(lines, [r#"{"ok":true,"stored":2}"#]);
    let hash = sheet().split_once('.').unwrap().0.to_string();
    assert_eq!(
        t.calls[1].value("--header"),
        Some(format!("x-amz-content-sha256: {hash}").as_str()),
        "the signature must cover the file's hash, not UNSIGNED-PAYLOAD"
    );
    assert_eq!(
        t.calls[1].value("--upload-file"),
        Some(dir.join(sheet()).to_str().unwrap())
    );
}

#[test]
fn file_not_matching_its_name_is_not_sent() {
    let dir = temp("put-mismatch");
    fs::write(dir.join(photo()), PHOTO).unwrap();
    // The same size as the sheet, other content.
    fs::write(dir.join(sheet()), vec![b'x'; SHEET.len()]).unwrap();
    let mut t = Fake::unused();
    let lines = handle(
        &req(
            "put",
            &format!(
                r#""dir":"{}",{}"#,
                dir.display(),
                names(&[&photo(), &sheet()])
            ),
        ),
        &env(),
        &mut t,
    );
    assert_refused(&lines);
    assert!(last(&lines).contains("SHA-256"));
    assert!(
        t.calls.is_empty(),
        "no upload may start before every file is checked"
    );
}

#[test]
fn put_entry_that_is_not_a_regular_file_is_refused() {
    let dir = temp("put-link");
    let outside = temp("put-outside");
    fs::write(outside.join("photo"), PHOTO).unwrap();
    symlink(outside.join("photo"), dir.join(photo())).unwrap();
    fs::create_dir(dir.join(sheet())).unwrap();
    for n in [photo(), sheet()] {
        let mut t = Fake::unused();
        let lines = handle(
            &req(
                "put",
                &format!(r#""dir":"{}",{}"#, dir.display(), names(&[&n])),
            ),
            &env(),
            &mut t,
        );
        assert_refused(&lines);
    }
}

#[test]
fn put_folder_that_is_a_link_is_refused() {
    let real = temp("put-real");
    fs::write(real.join(photo()), PHOTO).unwrap();
    let base = temp("put-base");
    symlink(&real, base.join("dir")).unwrap();
    let mut t = Fake::unused();
    let lines = handle(
        &req(
            "put",
            &format!(
                r#""dir":"{}",{}"#,
                base.join("dir").display(),
                names(&[&photo()])
            ),
        ),
        &env(),
        &mut t,
    );
    assert_refused(&lines);
}

// Get.

fn get_line(dir: &std::path::Path, list: &[&str]) -> String {
    req(
        "get",
        &format!(r#""dir":"{}",{}"#, dir.display(), names(list)),
    )
}

fn entries(dir: &std::path::Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

#[test]
fn get_writes_each_held_object_and_skips_a_missing_one() {
    let dir = temp("get-two");
    let p = photo();
    let mut t = Fake::new(move |c| {
        let out = c.value("--output").unwrap();
        assert!(out.ends_with(".part"), "{out}");
        if c.url().ends_with(&p) {
            fs::write(out, PHOTO).unwrap();
            reply(200, "")
        } else {
            fs::write(out, "<Error><Code>NoSuchKey</Code></Error>").unwrap();
            reply(404, "")
        }
    });
    let lines = handle(&get_line(&dir, &[&photo(), &sheet()]), &env(), &mut t);
    assert_eq!(lines, [r#"{"ok":true}"#]);
    assert_eq!(entries(&dir), [photo()]);
    assert_eq!(fs::read(dir.join(photo())).unwrap(), PHOTO);
    assert!(
        t.calls
            .iter()
            .all(|c| c.value("--max-filesize") == Some("1073741824"))
    );
}

#[test]
fn download_that_stops_halfway_leaves_no_file() {
    let dir = temp("get-partial");
    let mut t = Fake::new(|c| {
        fs::write(c.value("--output").unwrap(), &PHOTO[..5]).unwrap();
        // curl's exit status 18: a partial file.
        Outcome {
            exit: Some(18),
            stdout: b"\n200".to_vec(),
        }
    });
    let lines = handle(&get_line(&dir, &[&photo()]), &env(), &mut t);
    assert_refused(&lines);
    assert!(last(&lines).contains("exit status 18"));
    assert!(entries(&dir).is_empty(), "{:?}", entries(&dir));
}

#[test]
fn second_object_failing_leaves_no_file_for_it() {
    let dir = temp("get-second-fails");
    let p = photo();
    let mut t = Fake::new(move |c| {
        let out = c.value("--output").unwrap();
        if c.url().ends_with(&p) {
            fs::write(out, PHOTO).unwrap();
            reply(200, "")
        } else {
            fs::write(out, "partial").unwrap();
            Outcome {
                exit: Some(56),
                stdout: b"\n200".to_vec(),
            }
        }
    });
    let lines = handle(&get_line(&dir, &[&photo(), &sheet()]), &env(), &mut t);
    assert_refused(&lines);
    assert!(!entries(&dir).iter().any(|e| e.contains(&sheet())));
}

#[test]
fn get_folder_that_is_a_link_is_refused() {
    let real = temp("get-real");
    let base = temp("get-base");
    symlink(&real, base.join("dir")).unwrap();
    let mut t = Fake::unused();
    let lines = handle(&get_line(&base.join("dir"), &[&photo()]), &env(), &mut t);
    assert_refused(&lines);
    assert!(entries(&real).is_empty());
}

#[test]
fn get_folder_that_is_not_empty_is_refused() {
    let dir = temp("get-not-empty");
    fs::write(dir.join("left-over"), b"x").unwrap();
    let mut t = Fake::unused();
    assert_refused(&handle(&get_line(&dir, &[&photo()]), &env(), &mut t));
}

#[test]
fn get_writes_damaged_content_for_the_core_to_judge() {
    // The store holds other content of the same size. The program does not
    // vouch for content: it writes what it got, and the core's hash check
    // refuses it.
    let dir = temp("get-damaged");
    let mut t = Fake::new(|c| {
        fs::write(c.value("--output").unwrap(), vec![b'x'; PHOTO.len()]).unwrap();
        reply(200, "")
    });
    let lines = handle(&get_line(&dir, &[&photo()]), &env(), &mut t);
    assert_eq!(lines, [r#"{"ok":true}"#]);
    let got = fs::read(dir.join(photo())).unwrap();
    assert_eq!(got.len(), PHOTO.len());
    assert_ne!(name_for(&got, "png"), photo());
}

#[test]
fn curl_writing_a_link_instead_of_a_file_is_refused() {
    let dir = temp("get-curl-link");
    let mut t = Fake::new(|c| {
        symlink("/etc/hosts", c.value("--output").unwrap()).unwrap();
        reply(200, "")
    });
    let lines = handle(&get_line(&dir, &[&photo()]), &env(), &mut t);
    assert_refused(&lines);
    assert!(entries(&dir).is_empty());
}
