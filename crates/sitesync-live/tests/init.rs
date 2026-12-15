//! `sitesync-live init` against a stand-in `gh` and programs copied from a
//! folder, so nothing is built and nothing reaches GitHub.

use sitesync_live::Env;
use sitesync_live::adapters::File;
use sitesync_live::init::{InitOpts, init};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

/// `$HOME/gh-user` names the signed-in account, `$HOME/gh-repo` answers
/// `gh repo view`, and `$HOME/gh-signed-out` makes `gh auth status` fail.
const FAKE_GH: &str = r#"#!/bin/sh
case "$1 $2" in
"auth status") [ -f "$HOME/gh-signed-out" ] && exit 1; exit 0 ;;
"api user") cat "$HOME/gh-user" ;;
"repo view") cat "$HOME/gh-repo" ;;
*) echo "unexpected gh $*" >&2; exit 1 ;;
esac
"#;

fn git(dir: &Path, home: &Path, args: &[&str]) {
    let o = Command::new("git")
        .env("HOME", home)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.test",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "init.defaultBranch=main",
        ])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        o.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap().flatten() {
        let t = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &t);
        } else {
            fs::copy(e.path(), t).unwrap();
        }
    }
}

struct World {
    root: PathBuf,
    checkout: PathBuf,
    env: Env,
    opts: InitOpts,
}

fn world(name: &str, origin: &str, user: &str, view: &str, setup_git: bool) -> World {
    let root = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("sitesync-live-init-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let home = root.join("home");
    let bin = home.join("fakebin");
    fs::create_dir_all(&bin).unwrap();
    fs::write(bin.join("gh"), FAKE_GH).unwrap();
    fs::set_permissions(bin.join("gh"), fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(home.join("gh-user"), format!("{user}\n")).unwrap();
    fs::write(home.join("gh-repo"), format!("{view}\n")).unwrap();
    if setup_git {
        fs::write(
            home.join(".gitconfig"),
            "[credential \"https://github.com\"]\n\thelper = !gh auth git-credential\n",
        )
        .unwrap();
    }
    let checkout = root.join("checkout");
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("testsite"),
        &checkout.join("site"),
    );
    git(&checkout, &home, &["init", "--quiet"]);
    git(
        &checkout,
        &home,
        &[
            "remote",
            "add",
            "origin",
            &format!("https://github.com/{origin}.git"),
        ],
    );
    let programs = root.join("programs");
    fs::create_dir_all(&programs).unwrap();
    for p in [
        "sitesync",
        "sitesync-live",
        "sitesync-pages",
        "sitesync-claude",
        "sitesync-chatgpt",
    ] {
        fs::write(programs.join(p), "#!/bin/sh\n").unwrap();
        fs::set_permissions(programs.join(p), fs::Permissions::from_mode(0o755)).unwrap();
    }
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let env = Env {
        home: home.clone(),
        state_home: Some(root.join("state")),
        config_home: Some(root.join("config")),
        path,
        tty: false,
    };
    let opts = InitOpts {
        hosts: Some(vec!["pages".into()]),
        bin: Some(root.join("bin")),
        projects: vec![],
        test_site: None,
        programs: Some(programs),
    };
    World {
        root,
        checkout,
        env,
        opts,
    }
}

fn entry_keys(w: &World) -> Vec<String> {
    File::read(&w.env.adapters_file())
        .unwrap()
        .entries()
        .keys()
        .cloned()
        .collect()
}

#[test]
fn init_adds_a_pages_entry_beside_an_entry_for_another_repository() {
    let w = world("pages", "sam/reading-list", "sam", "WRITE\ttrue\tsam", true);
    // An entry the person already has, for another checkout and repository.
    let other = "/home/sam/src/other/site#pages";
    let mut f = File::empty();
    f.add(
        other,
        sitesync_live::adapters::claude_entry(
            &w.root
                .join("programs/sitesync-claude")
                .display()
                .to_string(),
            "Other",
        ),
    );
    fs::create_dir_all(w.env.config_dir()).unwrap();
    fs::set_permissions(w.env.config_dir(), fs::Permissions::from_mode(0o700)).unwrap();
    f.write(&w.env.adapters_file()).unwrap();
    let mut input: &[u8] = b"";
    let (ok, out) = init(&w.env, &w.checkout, &w.opts, &mut input).unwrap();
    assert!(ok, "{out:?}");
    let keys = entry_keys(&w);
    assert!(keys.contains(&other.to_string()), "{keys:?}");
    assert!(
        keys.contains(&format!("{}/site#pages", w.checkout.display())),
        "{keys:?}"
    );
    let after = File::read(&w.env.adapters_file()).unwrap();
    assert_eq!(after.get(other), f.get(other), "the existing entry changed");
    // The programs were installed, executable, outside the checkout, and a
    // folder missing from PATH is named.
    let mode = fs::metadata(w.root.join("bin/sitesync-pages"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o755);
    assert!(out.iter().any(|l| l.contains("is not on PATH")), "{out:?}");
    // Running it again keeps the entry.
    let (ok, out) = init(&w.env, &w.checkout, &w.opts, &mut input).unwrap();
    assert!(
        ok && out.iter().any(|l| l.starts_with("kept the existing entry")),
        "{out:?}"
    );
}

#[test]
fn init_refuses_the_upstream_repository_for_an_account_that_does_not_own_it() {
    let w = world(
        "upstream",
        "codekiln/sitesync",
        "sam",
        "WRITE\ttrue\tcodekiln",
        true,
    );
    let mut input: &[u8] = b"";
    let (ok, out) = init(&w.env, &w.checkout, &w.opts, &mut input).unwrap();
    assert!(!ok);
    assert!(out.iter().any(|l| l.contains("fork it")), "{out:?}");
    assert!(entry_keys(&w).is_empty());
}

#[test]
fn init_names_each_missing_pages_setting() {
    let w = world(
        "problems",
        "sam/reading-list",
        "sam",
        "READ\tfalse\tsam",
        false,
    );
    let mut input: &[u8] = b"";
    let (ok, out) = init(&w.env, &w.checkout, &w.opts, &mut input).unwrap();
    assert!(!ok);
    let text = out.join("\n");
    for want in ["gh auth setup-git", "cannot push", "Issues turned off"] {
        assert!(text.contains(want), "{want} missing from {text}");
    }
}

#[test]
fn init_without_a_gh_sign_in_says_to_sign_in() {
    let w = world(
        "signed-out",
        "sam/reading-list",
        "sam",
        "WRITE\ttrue\tsam",
        true,
    );
    fs::write(w.env.home.join("gh-signed-out"), "").unwrap();
    let mut input: &[u8] = b"";
    let (ok, out) = init(&w.env, &w.checkout, &w.opts, &mut input).unwrap();
    assert!(!ok && out.join("\n").contains("gh auth login"), "{out:?}");
}

#[test]
fn init_refuses_to_install_inside_the_checkout() {
    let mut w = world(
        "inside",
        "sam/reading-list",
        "sam",
        "WRITE\ttrue\tsam",
        true,
    );
    w.opts.bin = Some(w.checkout.join("bin"));
    let mut input: &[u8] = b"";
    let e = init(&w.env, &w.checkout, &w.opts, &mut input).unwrap_err();
    assert!(e.contains("inside the repository"), "{e}");
}

#[test]
fn init_refuses_a_test_site_that_is_a_demo_site() {
    let mut w = world(
        "real-site",
        "sam/reading-list",
        "sam",
        "WRITE\ttrue\tsam",
        true,
    );
    w.opts.hosts = Some(vec!["chatgpt".into()]);
    w.opts.projects = vec![("live-test".into(), "appgprj_fake0000000003".into())];
    w.opts.test_site = Some("appgprj_fake0000000003".into());
    let mut input: &[u8] = b"";
    let e = init(&w.env, &w.checkout, &w.opts, &mut input).unwrap_err();
    assert!(e.contains("a Site of its own"), "{e}");
}

fn claude_title_of(w: &World, site: &Path) -> Option<String> {
    let f = File::read(&w.env.adapters_file()).unwrap();
    let e = f.get(&format!("{}#claude", site.display()))?;
    sitesync_live::adapters::env_of(e, "SITESYNC_CLAUDE_TITLE")
}

#[test]
fn init_titles_each_demo_claude_copy_with_its_page_title() {
    let mut w = world(
        "titles",
        "sam/reading-list",
        "sam",
        "WRITE\ttrue\tsam",
        true,
    );
    // The repository's own demos, in place of the test site.
    let site = w.checkout.join("site");
    fs::remove_dir_all(&site).unwrap();
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../site"),
        &site,
    );
    w.opts.hosts = Some(vec!["claude".into()]);
    let mut input: &[u8] = b"";
    let (ok, out) = init(&w.env, &w.checkout, &w.opts, &mut input).unwrap();
    assert!(ok, "{out:?}");
    let mut demos = 0;
    for (dir, s) in sitesync_live::init::sites(&w.checkout).unwrap() {
        if !s.manifest.copies.iter().any(|c| c == "claude") {
            assert_eq!(claude_title_of(&w, &dir), None, "{}", dir.display());
            continue;
        }
        demos += 1;
        let page = sitesync_claude::page::title_of_file(&dir.join("index.html")).unwrap();
        assert!(!page.starts_with("sitesync demo: "), "{page}");
        assert_eq!(
            claude_title_of(&w, &dir).as_deref(),
            Some(page.as_str()),
            "{}",
            dir.display()
        );
    }
    assert!(demos >= 4, "only {demos} demos have a Claude copy");
}

#[test]
fn init_names_a_kept_claude_entry_whose_title_differs_from_the_page() {
    let mut w = world(
        "stale-title",
        "sam/reading-list",
        "sam",
        "WRITE\ttrue\tsam",
        true,
    );
    w.opts.hosts = Some(vec!["claude".into()]);
    let key = format!("{}/site#claude", w.checkout.display());
    let mut f = File::empty();
    f.add(
        &key,
        sitesync_live::adapters::claude_entry(
            &w.root
                .join("programs/sitesync-claude")
                .display()
                .to_string(),
            "sitesync demo: live-test",
        ),
    );
    fs::create_dir_all(w.env.config_dir()).unwrap();
    fs::set_permissions(w.env.config_dir(), fs::Permissions::from_mode(0o700)).unwrap();
    f.write(&w.env.adapters_file()).unwrap();
    let mut input: &[u8] = b"";
    let (_, out) = init(&w.env, &w.checkout, &w.opts, &mut input).unwrap();
    let warning = out
        .iter()
        .find(|l| l.starts_with("warning: the existing entry"))
        .unwrap_or_else(|| panic!("no warning in {out:?}"));
    assert!(
        warning.contains("\"sitesync demo: live-test\"")
            && warning.contains("\"sitesync live test\""),
        "{warning}"
    );
    // The entry is kept as it was.
    let after = File::read(&w.env.adapters_file()).unwrap();
    assert_eq!(after.get(&key), f.get(&key));
}

#[test]
fn init_refuses_a_demo_page_without_a_readable_title() {
    let mut w = world(
        "no-title",
        "sam/reading-list",
        "sam",
        "WRITE\ttrue\tsam",
        true,
    );
    w.opts.hosts = Some(vec!["claude".into()]);
    fs::write(w.checkout.join("site/index.html"), "<p>no title</p>").unwrap();
    let mut input: &[u8] = b"";
    let e = init(&w.env, &w.checkout, &w.opts, &mut input).unwrap_err();
    assert!(e.contains("no complete <title>"), "{e}");
    assert!(
        !w.env.adapters_file().exists(),
        "init wrote before refusing"
    );
}
