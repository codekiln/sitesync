#![forbid(unsafe_code)]
//! The `sitesync-live` command. It parses arguments, calls the library and
//! prints.

use sitesync_live::run::{self, Exit, TestOpts};
use sitesync_live::{Env, deploy, init};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const HELP: &str = "\
sitesync-live: deploy sitesync's demos and run its live tests in your own accounts

Usage: sitesync-live <command> [options]

Commands:
  init      Set up adapters for this checkout (mise run adapters:init)
  deploy    Publish the demos to your copies (mise run demo:deploy)
  test      Run the live test against throwaway copies (mise run live:test)
  resume    Continue a deploy or a live run after the agent's calls (mise run live:resume)
  teardown  Remove what an earlier live run created (mise run live:teardown)

Options:
  init      --hosts LIST  --bin DIR  --chatgpt-project SITE=ID  --test-site ID
  deploy    --hosts LIST  --yes
  test      --hosts LIST  --keep  --full  --yes
  resume    ORDER
  teardown  --run RUN | --all
  -V, --version  Print the version

LIST is a comma-separated list of pages, claude and chatgpt. Every command
keeps its state under $XDG_STATE_HOME/sitesync (~/.local/state/sitesync)
and writes nothing inside the checkout. deploy and test ask before they
write to a host; without a terminal they need --yes. See
docs/make-your-own-copy.md.

Exit status: 0 done, 1 a step failed or was skipped, or you declined,
2 error, 4 an agent must carry out a work order.";

fn checkout(env: &Env) -> Result<PathBuf, String> {
    let here = std::env::current_dir().map_err(|e| e.to_string())?;
    let top = sitesync_live::cmd::need(
        "git",
        &["rev-parse", "--show-toplevel"],
        &here,
        &env.child_env(),
    )?;
    std::fs::canonicalize(top.trim()).map_err(|e| e.to_string())
}

fn hosts(v: &str) -> Result<Vec<String>, String> {
    let h: Vec<String> = v
        .split(',')
        .map(|x| x.trim().to_string())
        .filter(|x| !x.is_empty())
        .collect();
    for x in &h {
        if !run::HOSTS.contains(&x.as_str()) {
            return Err(format!("--hosts: {x:?} is not pages, claude or chatgpt"));
        }
    }
    Ok(h)
}

fn print_exit(r: Result<(Exit, Vec<String>), String>) -> Result<u8, String> {
    let (exit, lines) = r?;
    for l in lines {
        println!("{}", l.trim_end());
    }
    Ok(match exit {
        Exit::Pass => 0,
        Exit::Fail => 1,
        Exit::Agent(o) => {
            println!("An agent must carry out this work order with the sitesync-agent-step skill,");
            println!("then run `sitesync-live resume ORDER`:");
            println!(
                "{{\"order\":{}}}",
                sitesync_sdk::site::quoted(&o.display().to_string())
            );
            4
        }
    })
}

fn main_inner(args: Vec<String>) -> Result<u8, String> {
    let env = Env::from_process()?;
    let mut it = args.into_iter();
    let cmd = it.next().unwrap_or_default();
    let rest: Vec<String> = it.collect();
    let mut stdin = std::io::stdin().lock();
    let flag = |name: &str| rest.iter().any(|a| a == name);
    let value = |name: &str| -> Result<Option<String>, String> {
        match rest.iter().position(|a| a == name) {
            None => Ok(None),
            Some(i) => rest
                .get(i + 1)
                .cloned()
                .map(Some)
                .ok_or(format!("{name} needs a value")),
        }
    };
    let known = |allowed: &[&str], with_value: &[&str]| -> Result<(), String> {
        let mut i = 0;
        while i < rest.len() {
            let a = rest[i].as_str();
            if with_value.contains(&a) {
                i += 2;
                continue;
            }
            if !allowed.contains(&a) {
                return Err(format!("{cmd}: unknown argument {a:?}\n\n{HELP}"));
            }
            i += 1;
        }
        Ok(())
    };
    match cmd.as_str() {
        "" | "-h" | "--help" | "help" => {
            println!("{HELP}");
            Ok(0)
        }
        "init" => {
            known(
                &[],
                &[
                    "--hosts",
                    "--bin",
                    "--chatgpt-project",
                    "--test-site",
                    "--programs",
                ],
            )?;
            let mut projects = Vec::new();
            let mut i = 0;
            while i < rest.len() {
                if rest[i] == "--chatgpt-project" {
                    let v = rest.get(i + 1).ok_or("--chatgpt-project needs SITE=ID")?;
                    let (k, id) = v.split_once('=').ok_or("--chatgpt-project needs SITE=ID")?;
                    projects.push((k.to_string(), id.to_string()));
                }
                i += 1;
            }
            let o = init::InitOpts {
                hosts: value("--hosts")?.map(|v| hosts(&v)).transpose()?,
                bin: value("--bin")?.map(PathBuf::from),
                projects,
                test_site: value("--test-site")?,
                programs: value("--programs")?.map(PathBuf::from),
            };
            let (ok, lines) = init::init(&env, &checkout(&env)?, &o, &mut stdin)?;
            for l in lines {
                println!("{l}");
            }
            Ok(if ok { 0 } else { 1 })
        }
        "deploy" => {
            known(&["--yes"], &["--hosts"])?;
            let h = value("--hosts")?.map(|v| hosts(&v)).transpose()?;
            print_exit(deploy::start(
                &env,
                &checkout(&env)?,
                h.as_deref(),
                flag("--yes"),
                &mut stdin,
            ))
        }
        "test" => {
            known(&["--yes", "--keep", "--full"], &["--hosts"])?;
            let o = TestOpts {
                hosts: value("--hosts")?.map(|v| hosts(&v)).transpose()?,
                keep: flag("--keep"),
                full: flag("--full"),
                yes: flag("--yes"),
            };
            print_exit(run::start(&env, &checkout(&env)?, &o, &mut stdin))
        }
        "resume" => {
            let [order] = rest.as_slice() else {
                return Err("usage: sitesync-live resume ORDER".into());
            };
            let order = Path::new(order);
            let l = sitesync_sdk::agent::read_order(&env.orders_dir(), order)?;
            if l.order.by.program != sitesync_sdk::agent::LIVE {
                return Err(format!(
                    "{}: the order is resumed by {}; run `{} resume ORDER`",
                    order.display(),
                    l.order.by.program,
                    l.order.by.program
                ));
            }
            let id = l.order.by.run.clone().unwrap_or_default();
            // resume never asks: the person agreed when the run started.
            if deploy::valid_id(&id) {
                print_exit(deploy::resume(&env, order, &id))
            } else {
                print_exit(run::resume(&env, order, &id))
            }
        }
        "teardown" => {
            known(&["--all"], &["--run"])?;
            if flag("--all") {
                let left = run::leftovers(&env)?;
                if left.is_empty() {
                    println!("no live run has anything left");
                }
                for l in left {
                    println!("{l}");
                }
                return Ok(0);
            }
            let r = value("--run")?.ok_or("teardown needs --run RUN or --all")?;
            print_exit(run::teardown(&env, &r))
        }
        other => Err(format!("no command {other:?}\n\n{HELP}")),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if matches!(args.first().map(String::as_str), Some("-V" | "--version")) {
        println!("sitesync-live {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    match main_inner(args) {
        Ok(c) => ExitCode::from(c),
        Err(e) => {
            eprintln!("sitesync-live: {}", sitesync_sdk::text::printable(&e));
            ExitCode::from(2)
        }
    }
}
