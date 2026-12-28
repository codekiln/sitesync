//! The person's adapters file and the harness's `live.json`: reading them,
//! adding entries without changing those that exist, and the entries each
//! adapter needs, with exactly its documented tool lists.

use crate::fsx;
use sitesync_sdk::json::{self, Value};
use sitesync_sdk::protocol::obj;
use std::collections::BTreeMap;
use std::path::Path;

/// The operations the Claude artifact adapter asks for, as
/// `docs/adapters.md` lists them.
pub const CLAUDE_READ: &[&str] = &[
    "find_artifact",
    "read_artifact",
    "list_artifact_files",
    "read_artifact_files",
    "read_artifact_declaration",
    "list_rows",
    "list_assets",
    "read_asset",
];
pub const CLAUDE_WRITE: &[&str] = &["publish_artifact", "declare_artifact_capabilities"];
/// The tools the ChatGPT Sites adapter asks for.
pub const CHATGPT_READ: &[&str] = &[
    "list_sites",
    "list_site_versions",
    "get_environment_variables",
    "get_deployment_status",
    "read_database_table_rows",
];
pub const CHATGPT_WRITE: &[&str] = &[
    "package_site",
    "update_environment_variables",
    "save_site_version",
    "deploy_site_version",
    "save_version_and_deploy_private",
];

fn s(x: &str) -> Value {
    Value::Str(x.into())
}

fn list(xs: &[&str]) -> Value {
    Value::Arr(xs.iter().map(|x| s(x)).collect())
}

fn env(pairs: &[(&str, &str)]) -> Value {
    Value::Obj(
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), s(v)))
            .collect::<BTreeMap<_, _>>(),
    )
}

/// The settings of a Pages entry.
pub struct PagesEntry<'a> {
    pub program: &'a str,
    pub path: &'a str,
    pub home: &'a str,
    pub repo: &'a str,
    pub work: &'a str,
    pub root_site: Option<&'a str>,
    pub branch: Option<&'a str>,
}

pub fn pages_entry(p: &PagesEntry) -> Value {
    let mut e = vec![
        ("PATH", p.path),
        ("HOME", p.home),
        ("SITESYNC_PAGES_REPO", p.repo),
        ("SITESYNC_PAGES_WORK", p.work),
    ];
    if let Some(r) = p.root_site {
        e.push(("SITESYNC_PAGES_ROOT_SITE", r));
    }
    if let Some(b) = p.branch {
        e.push(("SITESYNC_PAGES_BRANCH", b));
    }
    obj([("program", s(p.program)), ("env", env(&e))])
}

pub fn claude_entry(program: &str, title: &str) -> Value {
    obj([
        ("program", s(program)),
        ("env", env(&[("SITESYNC_CLAUDE_TITLE", title)])),
        (
            "tools",
            obj([("read", list(CLAUDE_READ)), ("write", list(CLAUDE_WRITE))]),
        ),
    ])
}

pub fn chatgpt_entry(program: &str, project: &str, title: &str) -> Value {
    obj([
        ("program", s(program)),
        (
            "env",
            env(&[
                ("SITESYNC_CHATGPT_PROJECT_ID", project),
                ("SITESYNC_CHATGPT_TITLE", title),
            ]),
        ),
        (
            "tools",
            obj([("read", list(CHATGPT_READ)), ("write", list(CHATGPT_WRITE))]),
        ),
    ])
}

/// An adapters file as JSON: `{"v":1,"adapters":{…},"git":{…}}`.
#[derive(Debug, Clone)]
pub struct File {
    pub top: BTreeMap<String, Value>,
}

impl File {
    pub fn empty() -> File {
        File {
            top: BTreeMap::from([
                ("v".to_string(), Value::Int(1)),
                ("adapters".to_string(), Value::Obj(BTreeMap::new())),
            ]),
        }
    }

    /// Read the file, or an empty one when it does not exist.
    pub fn read(p: &Path) -> Result<File, String> {
        let Some(bytes) = fsx::read_private(p)? else {
            return Ok(File::empty());
        };
        let v =
            json::parse_bytes(&bytes, json::LIMITS).map_err(|e| format!("{}: {e}", p.display()))?;
        let Value::Obj(top) = v else {
            return Err(format!("{}: not a JSON object", p.display()));
        };
        if !matches!(top.get("adapters"), Some(Value::Obj(_))) {
            return Err(format!("{}: has no adapters object", p.display()));
        }
        Ok(File { top })
    }

    pub fn entries(&self) -> &BTreeMap<String, Value> {
        match self.top.get("adapters") {
            Some(Value::Obj(a)) => a,
            _ => unreachable!("read checks the adapters object"),
        }
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.entries().get(key)
    }

    /// Add an entry when the key is free. Returns false, changing nothing,
    /// when an entry with the key exists.
    pub fn add(&mut self, key: &str, entry: Value) -> bool {
        let Some(Value::Obj(a)) = self.top.get_mut("adapters") else {
            unreachable!("read checks the adapters object")
        };
        if a.contains_key(key) {
            return false;
        }
        a.insert(key.to_string(), entry);
        true
    }

    /// Set the `git` environment when the file has none.
    pub fn git_env_if_missing(&mut self, path: &str, home: &str) {
        self.top
            .entry("git".to_string())
            .or_insert_with(|| obj([("env", env(&[("PATH", path), ("HOME", home)]))]));
    }

    /// Write the file next to its old self and rename it into place.
    pub fn write(&self, p: &Path) -> Result<(), String> {
        let mut text = json::to_string(&Value::Obj(self.top.clone()));
        text.push('\n');
        fsx::write_private(p, text.as_bytes())
    }

    /// Every ChatGPT project id named by any entry.
    pub fn project_ids(&self) -> Vec<(String, String)> {
        self.entries()
            .iter()
            .filter_map(|(k, e)| env_of(e, "SITESYNC_CHATGPT_PROJECT_ID").map(|p| (k.clone(), p)))
            .collect()
    }
}

/// One variable of an entry's `env`.
pub fn env_of(entry: &Value, k: &str) -> Option<String> {
    match entry {
        Value::Obj(e) => match e.get("env") {
            Some(Value::Obj(env)) => match env.get(k) {
                Some(Value::Str(v)) => Some(v.clone()),
                _ => None,
            },
            _ => None,
        },
        _ => None,
    }
}

/// A copy of an entry with its `env` changed: `set` adds or replaces,
/// `drop` removes.
pub fn with_env(entry: &Value, set: &[(&str, String)], drop: &[&str]) -> Value {
    let mut e = entry.clone();
    if let Value::Obj(o) = &mut e {
        let env = o
            .entry("env".to_string())
            .or_insert_with(|| Value::Obj(BTreeMap::new()));
        if let Value::Obj(env) = env {
            for k in drop {
                env.remove(*k);
            }
            for (k, v) in set {
                env.insert(k.to_string(), Value::Str(v.clone()));
            }
        }
    }
    e
}

/// The program of an entry.
pub fn program_of(entry: &Value) -> Option<String> {
    match entry {
        Value::Obj(e) => match e.get("program") {
            Some(Value::Str(p)) => Some(p.clone()),
            _ => None,
        },
        _ => None,
    }
}

/// The harness's settings, `live.json`: the ChatGPT test Site.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Live {
    pub chatgpt_project: Option<String>,
    pub chatgpt_title: String,
}

/// The title the person gives the standing ChatGPT test Site.
pub const TEST_SITE_TITLE: &str = "sitesync live test";

impl Live {
    pub fn read(p: &Path) -> Result<Live, String> {
        let mut live = Live {
            chatgpt_project: None,
            chatgpt_title: TEST_SITE_TITLE.into(),
        };
        let Some(bytes) = fsx::read_private(p)? else {
            return Ok(live);
        };
        let v =
            json::parse_bytes(&bytes, json::LIMITS).map_err(|e| format!("{}: {e}", p.display()))?;
        let bad = || {
            format!(
                "{}: expected {{\"v\":1,\"chatgpt\":{{\"project_id\":…,\"title\":…}}}}",
                p.display()
            )
        };
        let Value::Obj(o) = v else { return Err(bad()) };
        if let Some(c) = o.get("chatgpt") {
            let Value::Obj(c) = c else { return Err(bad()) };
            match c.get("project_id") {
                Some(Value::Str(id)) if sitesync_chatgpt::config::valid_project_id(id) => {
                    live.chatgpt_project = Some(id.clone())
                }
                None => {}
                _ => return Err(bad()),
            }
            match c.get("title") {
                Some(Value::Str(t)) if sitesync_chatgpt::config::valid_title(t) => {
                    live.chatgpt_title = t.clone()
                }
                None => {}
                _ => return Err(bad()),
            }
        }
        Ok(live)
    }

    pub fn write(&self, p: &Path) -> Result<(), String> {
        let mut c = BTreeMap::new();
        if let Some(id) = &self.chatgpt_project {
            c.insert("project_id".to_string(), s(id));
        }
        c.insert("title".to_string(), s(&self.chatgpt_title));
        let v = obj([("v", Value::Int(1)), ("chatgpt", Value::Obj(c))]);
        let mut text = json::to_string(&v);
        text.push('\n');
        fsx::write_private(p, text.as_bytes())
    }
}

/// Refuse a ChatGPT test Site that is a copy named in the person's own
/// adapter entries.
pub fn refuse_real_site(file: &File, project: &str) -> Result<(), String> {
    for (key, id) in file.project_ids() {
        if id == project {
            return Err(format!(
                "the ChatGPT test Site in live.json is the Site of the adapter entry {}; the live test writes only to a Site of its own",
                sitesync_sdk::site::quoted(&key)
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_existing_entry_is_never_changed() {
        let mut f = File::empty();
        assert!(f.add("pages", claude_entry("/bin/a", "x")));
        assert!(!f.add("pages", claude_entry("/bin/b", "y")));
        assert_eq!(program_of(f.get("pages").unwrap()).unwrap(), "/bin/a");
    }

    #[test]
    fn a_test_site_equal_to_an_adapter_entrys_site_is_refused() {
        let mut f = File::empty();
        f.add(
            "/home/sam/src/sitesync/site/chat#chatgpt",
            chatgpt_entry("/bin/c", "appgprj_fake0000000001", "sitesync demo: chat"),
        );
        let e = refuse_real_site(&f, "appgprj_fake0000000001").unwrap_err();
        assert!(e.contains("site/chat#chatgpt"), "{e}");
        assert!(refuse_real_site(&f, "appgprj_fake0000000002").is_ok());
    }

    #[test]
    fn agent_entries_get_exactly_the_documented_tools() {
        let e = json::to_string(&claude_entry("/bin/c", "t"));
        assert!(e.contains(r#""read":["find_artifact","read_artifact","list_artifact_files","read_artifact_files","read_artifact_declaration","list_rows","list_assets","read_asset"]"#), "{e}");
        assert!(
            e.contains(r#""write":["publish_artifact","declare_artifact_capabilities"]"#),
            "{e}"
        );
        let e = json::to_string(&chatgpt_entry("/bin/c", "appgprj_fake0000000001", "t"));
        assert!(e.contains(r#""write":["package_site","update_environment_variables","save_site_version","deploy_site_version","save_version_and_deploy_private"]"#), "{e}");
    }
}
