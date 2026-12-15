//! Finding the Site, checking it is this copy, and reading which build it
//! serves.

use crate::config::{Config, valid_commit, valid_plugin_id, valid_url};
use crate::results::{int, opt_text, same_project, structured, text};
use sitesync_agent_step::session::{Flow, Session, call};
use sitesync_sdk::json::Value;
use sitesync_sdk::protocol::{Call, valid_digest};
use std::collections::BTreeMap;

/// The most `list_sites` pages a request reads.
pub const MAX_PAGES: usize = 4;
/// The page size of `list_sites`.
const PAGE: i64 = 50;
/// The text an unknown digest hashes, so it differs from any build's digest.
const UNKNOWN_TAG: &str = "sitesync-chatgpt unknown build";
/// The Site's environment variables that hold the marker.
pub const DIGEST_VAR: &str = "SITESYNC_DIGEST";
pub const COMMIT_VAR: &str = "SITESYNC_COMMIT";

fn s(v: &str) -> Value {
    Value::Str(v.to_string())
}

/// The project id a request uses: `SITESYNC_CHATGPT_PROJECT_ID`, which the
/// record, when there is one, must match.
pub fn project_of(record: Option<&str>, cfg: &Config) -> Result<String, String> {
    match (record, &cfg.project_id) {
        (_, None) => Err(
            "SITESYNC_CHATGPT_PROJECT_ID is not set. Create the Site with the Sites plugin and set it to the Site's project id"
                .into(),
        ),
        (Some(r), Some(p)) if r != p => Err(format!(
            "the record names Site {r} and SITESYNC_CHATGPT_PROJECT_ID names {p}; sitesync publishes only to the configured Site"
        )),
        (_, Some(p)) => Ok(p.clone()),
    }
}

/// What `list_sites` says about the Site.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub url: String,
    /// The Site is visible to its owner alone.
    pub private: bool,
}

/// What the Site shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    pub listed: Listed,
    /// The build digest the marker gives, or a digest of what the Site
    /// shows when the marker does not describe it (see [`unknown`]).
    pub digest: String,
    /// The revision of the Site's environment variables.
    pub env_revision: i64,
}

/// The digest `status` answers when it cannot tell which build the Site
/// serves. No build has it, so `plan` lists a publish; and it changes with
/// the latest version, its deployment and the environment, so a version
/// saved after `plan` makes `publish` refuse.
fn unknown(latest: Option<&Latest>, dep: Option<&Deployment>, env: &Env) -> String {
    let mut h = sitesync_sdk::digest::Sha256::new();
    h.update(UNKNOWN_TAG.as_bytes());
    for part in [
        latest.map_or("", |l| l.id.as_str()),
        latest.and_then(|l| l.commit.as_deref()).unwrap_or(""),
        dep.map_or("", |d| d.id.as_str()),
        dep.map_or("", |d| d.status.as_str()),
        &env.revision.to_string(),
        env.digest.as_deref().unwrap_or(""),
        env.commit.as_deref().unwrap_or(""),
    ] {
        h.update(b"\0");
        h.update(part.as_bytes());
    }
    format!("sha256:{}", sitesync_sdk::digest::hex(&h.finish()))
}

fn list_call(cursor: Option<&str>) -> Call {
    let mut args = vec![
        ("role".to_string(), s("owner")),
        ("limit".to_string(), Value::Int(PAGE)),
    ];
    if let Some(c) = cursor {
        args.push(("cursor".to_string(), s(c)));
    }
    Call {
        tool: "list_sites".into(),
        args: Value::Obj(args.into_iter().collect()),
    }
}

fn valid_cursor(c: &str) -> bool {
    !c.is_empty() && c.len() <= 4000 && c.bytes().all(|b| b.is_ascii_graphic())
}

/// Whether an access policy lets only the owner see the Site.
fn owner_only(item: &BTreeMap<String, Value>) -> bool {
    if item.get("access_mode") != Some(&s("custom")) {
        return false;
    }
    let Some(Value::Obj(p)) = item.get("access_policy") else {
        return false;
    };
    let empty = |k: &str| {
        matches!(p.get(k), None | Some(Value::Null)) || p.get(k) == Some(&Value::Arr(vec![]))
    };
    let one_owner = match (p.get("allowed_account_user_ids"), p.get("allowed_users")) {
        (Some(Value::Arr(ids)), Some(Value::Arr(users))) => {
            ids.len() == 1
                && users.len() == 1
                && matches!(&users[0], Value::Obj(u) if u.get("role") == Some(&s("owner")))
        }
        _ => false,
    };
    one_owner
        && empty("allowed_groups")
        && empty("allowed_workspace_group_ids")
        && empty("allowed_tenant_group_ids")
        && matches!(p.get("external_visitor_count"), None | Some(Value::Int(0)))
}

/// Read one `list_sites` page: the Site's entry if it is on the page, and
/// the next page's cursor.
pub fn read_page(
    out: &str,
    project: &str,
    cfg: &Config,
) -> Result<(Option<Listed>, Option<String>), String> {
    let tool = "list_sites";
    let o = structured(tool, out)?;
    let Some(Value::Arr(items)) = o.get("items") else {
        return Err("the list_sites result has no items list".into());
    };
    let mut found = None;
    for it in items {
        let Value::Obj(it) = it else { continue };
        if it.get("id") != Some(&s(project)) {
            continue;
        }
        if found.is_some() {
            return Err(format!("the list_sites result lists Site {project} twice"));
        }
        if it.get("current_user_role") != Some(&s("owner")) {
            return Err(format!(
                "Site {project} is not yours; sitesync publishes only to a Site you own"
            ));
        }
        if it.get("status") != Some(&s("active")) {
            return Err(format!("Site {project} is not active"));
        }
        let title = text(it, "title", tool)?;
        if title != cfg.title {
            return Err(format!(
                "Site {project} is titled {:?}, not {:?}; it may be another Site. If it is this copy, set SITESYNC_CHATGPT_TITLE to its title",
                sitesync_sdk::text::printable(&sitesync_agent_step::session::cut(title, 200)),
                cfg.title
            ));
        }
        let url = match opt_text(it, "current_live_url", tool)? {
            None => {
                return Err(format!(
                    "Site {project} has no address yet. Deploy it once with the Sites plugin, then run the command again"
                ));
            }
            Some(u) if valid_url(u) => u.trim_end_matches('/').to_string(),
            Some(_) => {
                return Err(format!(
                    "Site {project}'s address is not a plain https://….chatgpt.site address; sitesync does not support custom domains"
                ));
            }
        };
        match it.get("access_mode") {
            Some(Value::Str(m))
                if ["custom", "workspace_all", "public", "admins_only"].contains(&m.as_str()) => {}
            _ => {
                return Err(format!(
                    "Site {project}'s audience is not one sitesync knows, so it will not choose a deploy call for it"
                ));
            }
        }
        found = Some(Listed {
            url,
            private: owner_only(it),
        });
    }
    let next = match o.get("cursor") {
        None | Some(Value::Null) => None,
        Some(Value::Str(c)) if c.is_empty() => None,
        Some(Value::Str(c)) if valid_cursor(c) => Some(c.clone()),
        _ => return Err("the list_sites result's cursor is not a cursor".into()),
    };
    Ok((found, next))
}

/// The latest saved version, from `list_site_versions`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Latest {
    id: String,
    commit: Option<String>,
    deployment: Option<String>,
}

fn read_versions(out: &str, project: &str) -> Result<Option<Latest>, String> {
    let tool = "list_site_versions";
    let o = structured(tool, out)?;
    let Some(Value::Arr(items)) = o.get("items") else {
        return Err("the list_site_versions result has no items list".into());
    };
    let Some(first) = items.first() else {
        return Ok(None);
    };
    if items.len() > 1 {
        return Err(
            "the list_site_versions result holds more versions than the one asked for".into(),
        );
    }
    let Value::Obj(v) = first else {
        return Err("the list_site_versions result holds a version that is not an object".into());
    };
    same_project(v, project, tool)?;
    let id = text(v, "id", tool)?;
    if !valid_plugin_id(id) {
        return Err("the list_site_versions result's version id is malformed".into());
    }
    let commit = match v.get("source") {
        Some(Value::Obj(src)) => match opt_text(src, "commit_sha", tool)? {
            Some(c) if valid_commit(c) => Some(c.to_string()),
            Some(_) => return Err("the list_site_versions result's commit_sha is malformed".into()),
            None => None,
        },
        _ => None,
    };
    let deployment = match opt_text(v, "deployment_id", tool)? {
        Some(d) if valid_plugin_id(d) => Some(d.to_string()),
        Some(_) => return Err("the list_site_versions result's deployment_id is malformed".into()),
        None => None,
    };
    Ok(Some(Latest {
        id: id.to_string(),
        commit,
        deployment,
    }))
}

/// The marker and the environment's revision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Env {
    pub revision: i64,
    pub digest: Option<String>,
    pub commit: Option<String>,
}

/// A secret variable's name as the adapter may repeat it: `[A-Za-z0-9_]{1,64}`.
fn plain_var_name(k: &str) -> bool {
    !k.is_empty() && k.len() <= 64 && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Read a `get_environment_variables` or `update_environment_variables`
/// result. A secret variable never counts as the marker, and a result that
/// shows a secret variable's value is refused without repeating the value:
/// the value is already in the work order and the agent's session.
pub fn read_env(out: &str, project: &str, tool: &str) -> Result<Env, String> {
    let o = structured(tool, out)?;
    let Some(Value::Arr(entries)) = o.get("entries") else {
        return Err(format!("the {tool} result has no entries list"));
    };
    // Look for a secret's value first, before any other check can stop the
    // read, so a shown value is always reported.
    for e in entries {
        let Value::Obj(e) = e else { continue };
        if e.get("is_secret") == Some(&Value::Bool(true)) {
            let shown = match e.get("value") {
                None | Some(Value::Null) => false,
                Some(Value::Str(v)) => !v.is_empty(),
                Some(_) => true,
            };
            if shown {
                let name = match e.get("key") {
                    Some(Value::Str(k)) if plain_var_name(k) => format!("the secret {k}"),
                    _ => "a secret variable".to_string(),
                };
                return Err(format!(
                    "the saved {tool} result shows the value of {name}. The work order folder of this command now holds that value: delete the folder, rotate the key where it was made, and set the new key as a Site secret with the Sites plugin; sitesync never reads a secret"
                ));
            }
        }
    }
    same_project(&o, project, tool)?;
    let revision = int(&o, "revision", tool)?;
    let (mut digest, mut commit) = (None, None);
    for e in entries {
        let Value::Obj(e) = e else { continue };
        if e.get("is_secret") == Some(&Value::Bool(true)) {
            continue;
        }
        let (Some(Value::Str(k)), Some(Value::Str(v))) = (e.get("key"), e.get("value")) else {
            continue;
        };
        if k == DIGEST_VAR && valid_digest(v) {
            digest = Some(v.clone());
        } else if k == COMMIT_VAR && valid_commit(v) {
            commit = Some(v.clone());
        }
    }
    Ok(Env {
        revision,
        digest,
        commit,
    })
}

/// A deployment, from `get_deployment_status` or a deploy call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deployment {
    pub id: String,
    pub version: String,
    pub publish: bool,
    pub status: String,
    pub env_revision: Option<i64>,
    pub url: Option<String>,
    pub failure: Option<String>,
}

impl Deployment {
    /// The deployment has not ended yet.
    pub fn running(&self) -> bool {
        ["pending", "building", "publishing"].contains(&self.status.as_str())
    }
}

/// Read a deployment result.
pub fn read_deployment(out: &str, project: &str, tool: &str) -> Result<Deployment, String> {
    let o = structured(tool, out)?;
    same_project(&o, project, tool)?;
    let id = text(&o, "id", tool)?;
    let version = text(&o, "version_id", tool)?;
    if !valid_plugin_id(id) || !valid_plugin_id(version) {
        return Err(format!("the {tool} result's ids are malformed"));
    }
    let status = text(&o, "status", tool)?;
    if !["pending", "building", "publishing", "succeeded", "failed"].contains(&status) {
        return Err(format!(
            "the {tool} result's status is not one sitesync knows"
        ));
    }
    let env_revision = match o.get("env_set_revision") {
        Some(Value::Int(n)) => Some(*n),
        _ => None,
    };
    let url = match opt_text(&o, "url", tool)? {
        Some(u) if valid_url(u) => Some(u.trim_end_matches('/').to_string()),
        _ => None,
    };
    let failure = opt_text(&o, "failure_message", tool)?
        .map(|f| sitesync_sdk::text::printable(&sitesync_agent_step::session::cut(f, 1000)));
    Ok(Deployment {
        id: id.to_string(),
        version: version.to_string(),
        publish: o.get("type") == Some(&s("publish")),
        status: status.to_string(),
        env_revision,
        url,
        failure,
    })
}

/// The call that reads a deployment.
pub fn deployment_call(project: &str, id: &str) -> Call {
    call(
        "get_deployment_status",
        [("project_id", s(project)), ("deployment_id", s(id))],
    )
}

/// Find the Site in `list_sites`, reading `first` (the first page's
/// result) and asking for later pages with `also` calls in the same rounds.
/// Returns the Site's entry and the results of the `also` calls.
fn find(
    sess: &mut Session,
    project: &str,
    cfg: &Config,
    first_extra: Vec<Call>,
) -> Result<(Listed, Vec<String>), Flow> {
    let mut calls = vec![list_call(None)];
    calls.extend(first_extra);
    let out = sess.ask(calls)?;
    let (mut found, mut cursor) = read_page(&out[0], project, cfg)?;
    let extras = out[1..].to_vec();
    let mut pages = 1;
    while found.is_none() {
        let Some(c) = cursor else { break };
        if pages >= MAX_PAGES {
            return Err(Flow::Fail(format!(
                "Site {project} is not on the first {MAX_PAGES} pages of your Sites"
            )));
        }
        let out = sess.ask(vec![list_call(Some(&c))])?;
        (found, cursor) = read_page(&out[0], project, cfg)?;
        pages += 1;
    }
    match found {
        Some(l) => Ok((l, extras)),
        None => Err(Flow::Fail(format!(
            "Site {project} is not among the Sites you own; check SITESYNC_CHATGPT_PROJECT_ID"
        ))),
    }
}

/// Check that the Site is this copy, without reading its build.
pub fn check_owner(sess: &mut Session, project: &str, cfg: &Config) -> Result<Listed, Flow> {
    Ok(find(sess, project, cfg, Vec::new())?.0)
}

/// Read what the Site shows: its entry, and the build digest the marker
/// gives when the latest saved version is the one the marker describes and
/// is live with the marker's environment.
pub fn inspect(sess: &mut Session, project: &str, cfg: &Config) -> Result<Shown, Flow> {
    let extra = vec![
        call(
            "list_site_versions",
            [("project_id", s(project)), ("limit", Value::Int(1))],
        ),
        call("get_environment_variables", [("project_id", s(project))]),
    ];
    let (listed, out) = find(sess, project, cfg, extra)?;
    let latest = read_versions(&out[0], project)?;
    let env = read_env(&out[1], project, "get_environment_variables")?;
    let dep = match latest.as_ref().and_then(|l| l.deployment.clone()) {
        None => None,
        Some(id) => {
            let r = sess.ask(vec![deployment_call(project, &id)])?;
            let dp = read_deployment(&r[0], project, "get_deployment_status")?;
            if dp.id != id {
                return Err(Flow::Fail(
                    "the get_deployment_status result names another deployment; refusing it".into(),
                ));
            }
            if dp.running() {
                return Err(Flow::Fail(format!(
                    "deployment {id} of Site {project} is still {}; run the command again when it ends",
                    dp.status
                )));
            }
            Some(dp)
        }
    };
    let digest = match (&latest, &dep, &env.digest, &env.commit) {
        (Some(l), Some(dp), Some(d), Some(c))
            if l.commit.as_deref() == Some(c.as_str())
                && dp.publish
                && dp.status == "succeeded"
                && dp.version == l.id
                && dp.env_revision == Some(env.revision) =>
        {
            d.clone()
        }
        _ => unknown(latest.as_ref(), dep.as_ref(), &env),
    };
    Ok(Shown {
        listed,
        digest,
        env_revision: env.revision,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> Config {
        Config {
            project_id: Some("p1".into()),
            title: "Reading list".into(),
            binding: "DB".into(),
            table: "rows".into(),
        }
    }

    fn item(extra: &str) -> String {
        format!(
            r#"{{"items":[{{"id":"p1","title":"Reading list","status":"active","current_user_role":"owner","current_live_url":"https://reading-list.chatgpt.site","access_mode":"custom","access_policy":{{"allowed_account_user_ids":["u1"],"allowed_users":[{{"role":"owner"}}],"allowed_groups":[],"allowed_workspace_group_ids":[],"allowed_tenant_group_ids":[],"external_visitor_count":0}}{extra}}}],"cursor":null}}"#
        )
    }

    #[test]
    fn an_owner_private_site_is_found() {
        let (l, next) = read_page(&item(""), "p1", &cfg()).unwrap();
        let l = l.unwrap();
        assert!(l.private);
        assert_eq!(l.url, "https://reading-list.chatgpt.site");
        assert!(next.is_none());
    }

    #[test]
    fn a_site_shared_with_a_group_is_not_private() {
        let t = item("").replace(r#""allowed_groups":[]"#, r#""allowed_groups":[{"id":"g"}]"#);
        let (l, _) = read_page(&t, "p1", &cfg()).unwrap();
        assert!(!l.unwrap().private);
    }

    #[test]
    fn a_site_with_another_title_is_refused() {
        let t = item("").replace("Reading list", "Tax notes");
        assert!(read_page(&t, "p1", &cfg()).unwrap_err().contains("titled"));
    }

    #[test]
    fn a_site_the_user_only_edits_is_refused() {
        let t = item("").replace(
            r#""current_user_role":"owner""#,
            r#""current_user_role":"editor""#,
        );
        assert!(
            read_page(&t, "p1", &cfg())
                .unwrap_err()
                .contains("not yours")
        );
    }

    #[test]
    fn a_site_with_a_custom_domain_is_refused() {
        let t = item("").replace(
            "https://reading-list.chatgpt.site",
            "https://reading.example.test",
        );
        assert!(
            read_page(&t, "p1", &cfg())
                .unwrap_err()
                .contains("custom domains")
        );
    }

    #[test]
    fn a_record_naming_another_site_is_refused() {
        assert!(
            project_of(Some("p2"), &cfg())
                .unwrap_err()
                .contains("configured")
        );
        assert!(project_of(Some("p1"), &cfg()).is_ok());
        let mut c = cfg();
        c.project_id = None;
        assert!(project_of(None, &c).is_err());
    }

    #[test]
    fn a_secret_variable_never_counts_as_the_marker() {
        let e = read_env(
            r#"{"project_id":"p1","revision":3,"entries":[{"key":"SITESYNC_DIGEST","is_secret":true},{"key":"OPENAI_API_KEY","value":null,"is_secret":true}]}"#,
            "p1",
            "get_environment_variables",
        )
        .unwrap();
        assert_eq!(e.digest, None);
        assert_eq!(e.revision, 3);
    }

    #[test]
    fn a_result_that_shows_a_secret_value_is_refused_without_repeating_it() {
        let d = format!("sha256:{}", "a".repeat(64));
        for t in [
            r#"{"project_id":"p1","revision":3,"entries":[{"key":"OPENAI_API_KEY","value":"sk-fake","is_secret":true}]}"#.to_string(),
            format!(r#"{{"project_id":"p1","revision":3,"entries":[{{"key":"SITESYNC_DIGEST","value":"{d}","is_secret":true}}]}}"#),
        ] {
            let e = read_env(&t, "p1", "update_environment_variables").unwrap_err();
            assert!(e.contains("delete the folder") && e.contains("rotate"), "{e}");
            assert!(!e.contains("sk-fake") && !e.contains(&d), "{e}");
        }
        let e = read_env(
            r#"{"project_id":"p1","revision":3,"entries":[{"key":"OPENAI_API_KEY","value":"sk-fake","is_secret":true}]}"#,
            "p1",
            "get_environment_variables",
        )
        .unwrap_err();
        assert!(e.contains("OPENAI_API_KEY"), "{e}");
    }

    #[test]
    fn versions_for_another_site_are_refused() {
        let t = r#"{"items":[{"id":"p2~v1","project_id":"p2","source":{"commit_sha":null}}]}"#;
        assert!(read_versions(t, "p1").unwrap_err().contains("another Site"));
    }
}
