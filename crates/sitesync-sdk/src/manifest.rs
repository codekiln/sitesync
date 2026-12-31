//! The manifest: one file per site that declares its copies, its collections,
//! its features and, per collection or feature and copy, what a reader gets
//! there. Parsing turns the text into types where a link with no reason, a
//! link to a copy that cannot write or use the feature, or a missing copy
//! cannot be represented.

use crate::json::Value;
use crate::text::Pattern;
use std::collections::{BTreeMap, BTreeSet};

/// Names that the merge stamps on every row; a field may not take one.
pub const RESERVED: [&str; 7] = [
    "id",
    "host",
    "host_id",
    "author_id",
    "author_name",
    "created_at",
    "source_url",
];

/// The key that marks a line of a rows file as a tombstone: a row the owner
/// removed. A collection that declares a field of this name, as one written
/// before tombstones existed may, has no tombstones; see
/// [`Collection::has_tombstones`].
pub const REMOVED: &str = "removed";

/// The origin of a row written by hand in git, not pulled from a host.
pub const GIT_ORIGIN: &str = "git";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Append,
    State,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    Git,
    HostOnly,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Access {
    Write,
    Form { template: String },
    Link { to: String, reason: String },
    None { reason: String },
}

#[derive(Debug, Clone)]
pub enum Type {
    Text {
        max: Option<usize>,
        pattern: Option<Pattern>,
    },
    Int {
        min: Option<i64>,
        max: Option<i64>,
    },
    Bool,
    /// A file a reader uploaded, stored in git as `<sha256>.<ext>` under
    /// the site's `data/files/`; `max_bytes` caps the file as sent.
    Image {
        max_bytes: usize,
    },
    /// A PDF, MP3, MP4 or WAV file a reader uploaded or the owner imported,
    /// kept only in the site's media store as `<sha256>.<ext>`; `types`
    /// lists the kinds accepted and `max_bytes` caps the file as sent.
    File {
        types: Vec<FileType>,
        max_bytes: usize,
    },
}

/// A kind of file a `file` field accepts, recognized by its leading
/// signature alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum FileType {
    Pdf,
    Mp3,
    Mp4,
    Wav,
}

impl FileType {
    pub const ALL: [FileType; 4] = [FileType::Pdf, FileType::Mp3, FileType::Mp4, FileType::Wav];

    /// The name in the manifest, which is also the file's extension.
    pub fn name(self) -> &'static str {
        match self {
            FileType::Pdf => "pdf",
            FileType::Mp3 => "mp3",
            FileType::Mp4 => "mp4",
            FileType::Wav => "wav",
        }
    }

    pub fn from_name(s: &str) -> Option<FileType> {
        FileType::ALL.into_iter().find(|t| t.name() == s)
    }
}

/// The `max_bytes` a `file` field gets when it names none: 2 MiB.
pub const FILE_MAX_BYTES_DEFAULT: usize = 2 * 1024 * 1024;
/// The largest `max_bytes` a `file` field may name: 1 GiB.
pub const FILE_MAX_BYTES_CAP: usize = 1 << 30;
/// The largest file a host adapter may carry for a `file` field, whatever
/// its `max_bytes`: a larger one arrives through `sitesync media import`.
pub const FILE_ADAPTER_MAX_BYTES: usize = 8 * 1024 * 1024;

/// Where a site keeps the files its rows name: the store the manifest's
/// `media` names. Without `media`, a site keeps images in `data/files/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Media {
    pub store: String,
}

/// The `max_bytes` an `image` field gets when it names none: 2 MiB.
pub const IMAGE_MAX_BYTES_DEFAULT: usize = 2 * 1024 * 1024;
/// The largest `max_bytes` an `image` field may name: 4 MiB.
pub const IMAGE_MAX_BYTES_CAP: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct Field {
    pub ty: Type,
    pub required: bool,
}

#[derive(Debug, Clone)]
pub struct Collection {
    pub kind: Kind,
    pub reach: Reach,
    pub target: Option<String>,
    pub fields: Vec<(String, Field)>,
    pub on: BTreeMap<String, Access>,
    /// `publish`: whether `sitesync export` gives the collection's rows to
    /// a build. Allowed only in a site with `data`; false when absent, so a
    /// collection of a data repository stays private unless it says so.
    pub publish: bool,
}

impl Collection {
    /// Whether a line of the collection's rows file can be a tombstone: the
    /// collection declares no field named [`REMOVED`]. In one that does,
    /// `"removed": true` is that field's value and every line is a row.
    pub fn has_tombstones(&self) -> bool {
        !self.fields.iter().any(|(n, _)| n == REMOVED)
    }

    /// Whether the collection has an `image` field.
    pub fn has_image(&self) -> bool {
        self.fields
            .iter()
            .any(|(_, f)| matches!(f.ty, Type::Image { .. }))
    }

    /// Whether the collection has an `image` or a `file` field: a field
    /// whose value names an uploaded file.
    pub fn has_upload(&self) -> bool {
        self.fields.iter().any(|(_, f)| f.ty.is_upload())
    }
}

impl Type {
    /// Whether a value of this type names an uploaded file.
    pub fn is_upload(&self) -> bool {
        matches!(self, Type::Image { .. } | Type::File { .. })
    }

    /// The extensions a value of this type may end with; empty for a type
    /// that names no file.
    pub fn extensions(&self) -> Vec<&'static str> {
        match self {
            Type::Image { .. } => vec!["png", "jpg", "gif", "webp"],
            Type::File { types, .. } => types.iter().map(|t| t.name()).collect(),
            _ => Vec::new(),
        }
    }

    /// The most bytes a file of this type may hold, for an upload type.
    pub fn max_bytes(&self) -> Option<usize> {
        match self {
            Type::Image { max_bytes } | Type::File { max_bytes, .. } => Some(*max_bytes),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Manifest {
    pub site: String,
    /// The schema the site's rows follow: a positive integer, 1 when the
    /// manifest has no `schema`.
    pub schema: u64,
    pub copies: Vec<String>,
    pub collections: BTreeMap<String, Collection>,
    pub features: BTreeMap<String, Feature>,
    /// The secrets the site needs, by name. Names, purposes and answers
    /// only: sitesync never holds or reads a value.
    pub secrets: BTreeMap<String, Secret>,
    /// The store that holds the site's uploads, when the manifest names one.
    pub media: Option<Media>,
    /// `data`: the site's rows live in a separate checkout, given with
    /// `--data DIR`, whose `sitesync-data.json` carries this id.
    pub data: Option<Data>,
}

/// The manifest's `data` object: an opaque id the owner made up once. It
/// names no repository, owner or host, and the core builds no path or
/// address from it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Data {
    pub id: String,
}

/// A data id: 16 to 64 lowercase letters and digits.
pub fn valid_data_id(s: &str) -> bool {
    (16..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

fn data(v: &Value) -> Result<Data, String> {
    let o = obj(v, "data", &["id"])?;
    match o.get("id") {
        Some(Value::Str(id)) if valid_data_id(id) => Ok(Data { id: id.clone() }),
        Some(_) => Err(
            "data.id: expected 16 to 64 lowercase letters and digits, which name no repository"
                .into(),
        ),
        None => Err("data: needs id, 16 to 64 lowercase letters and digits".into()),
    }
}

/// A host ability a feature needs. The names are fixed here; adding one is
/// a code change and a spec change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Ability {
    Ai,
    Presence,
    Speech,
    Dictation,
    Upload,
    Connectors,
}

impl Ability {
    pub const ALL: [Ability; 6] = [
        Ability::Ai,
        Ability::Presence,
        Ability::Speech,
        Ability::Dictation,
        Ability::Upload,
        Ability::Connectors,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Ability::Ai => "ai",
            Ability::Presence => "presence",
            Ability::Speech => "speech",
            Ability::Dictation => "dictation",
            Ability::Upload => "upload",
            Ability::Connectors => "connectors",
        }
    }

    pub fn from_name(s: &str) -> Option<Ability> {
        Ability::ALL.into_iter().find(|a| a.name() == s)
    }

    /// Every ability name, for an error message.
    pub fn names() -> String {
        Ability::ALL.map(Ability::name).join(", ")
    }
}

/// What a reader gets from a feature on one copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    Use,
    Link { to: String, reason: String },
    None { reason: String },
}

/// The connector server and tools a `connectors` feature calls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Connector {
    server: String,
    tools: Vec<String>,
}

impl Connector {
    pub fn server(&self) -> &str {
        &self.server
    }
    pub fn tools(&self) -> &[String] {
        &self.tools
    }
}

/// A feature: one host ability and, for every copy, what a reader gets.
/// Only the parser builds one, so a feature always answers every copy, is
/// used on at least one, links only to a copy that uses it, and holds a
/// connector exactly when its ability is `connectors`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Feature {
    ability: Ability,
    connector: Option<Connector>,
    secrets: Vec<String>,
    on: BTreeMap<String, Entry>,
}

impl Feature {
    pub fn ability(&self) -> Ability {
        self.ability
    }
    pub fn connector(&self) -> Option<&Connector> {
        self.connector.as_ref()
    }
    pub fn on(&self) -> &BTreeMap<String, Entry> {
        &self.on
    }
}

impl Feature {
    /// The names of the secrets the feature needs, in the manifest's order.
    pub fn secrets(&self) -> &[String] {
        &self.secrets
    }
}

/// A secret's answer on one copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// The copy's host holds the secret.
    Use,
    /// The copy works without it.
    NotNeeded,
    /// The copy cannot hold it, and the reason says why.
    Unsupported { reason: String },
}

impl Answer {
    /// The answer in a word, as `check` prints it.
    pub fn text(&self) -> &'static str {
        match self {
            Answer::Use => "use",
            Answer::NotNeeded => "not-needed",
            Answer::Unsupported { .. } => "unsupported",
        }
    }
}

/// A secret the site needs: its purpose and, for every copy, an answer.
/// The manifest names secrets and never holds a value. Only the parser
/// builds one, so a secret always answers every copy and is used on one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Secret {
    purpose: String,
    on: BTreeMap<String, Answer>,
}

impl Secret {
    pub fn purpose(&self) -> &str {
        &self.purpose
    }
    pub fn on(&self) -> &BTreeMap<String, Answer> {
        &self.on
    }
}

/// The longest purpose or reason of a secret, in characters.
pub const MAX_SECRET_TEXT: usize = 500;

/// Keys a person might add to a secret to hold its value. Each gets its
/// own refusal, so the message can say the manifest holds no value.
const VALUE_KEYS: [&str; 8] = [
    "value", "values", "default", "secret", "token", "key", "password", "env",
];

/// A secret's name: 1 to 64 uppercase letters, digits and `_`, starting
/// with a letter, the form hosts use for a secret's name.
pub fn valid_secret_name(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && b.len() <= 64
        && b[0].is_ascii_uppercase()
        && b.iter()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == b'_')
}

/// Whether text looks like it holds a secret's value: a PEM block header,
/// or a run of 20 or more ASCII letters and digits that mixes both. This
/// cannot prove text holds no value; it catches the usual paste.
pub fn looks_like_value(s: &str) -> bool {
    if s.contains("-----BEGIN") {
        return true;
    }
    s.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| {
        w.len() >= 20
            && w.bytes().any(|b| b.is_ascii_alphabetic())
            && w.bytes().any(|b| b.is_ascii_digit())
    })
}

/// A secret's purpose or reason: non-empty, one line, at most
/// `MAX_SECRET_TEXT` characters, and not shaped like a value. The text is
/// never repeated in an error.
fn secret_text(v: Option<&Value>, at: &str) -> Result<String, String> {
    let Some(Value::Str(s)) = v else {
        return Err(format!("{at}: expected a non-empty string"));
    };
    if s.trim().is_empty() {
        return Err(format!("{at}: expected a non-empty string"));
    }
    if s.chars().count() > MAX_SECRET_TEXT || s.chars().any(char::is_control) {
        return Err(format!(
            "{at}: expected one line of at most {MAX_SECRET_TEXT} characters"
        ));
    }
    if looks_like_value(s) {
        return Err(format!(
            "{at}: looks like a secret value; the manifest names secrets and never holds one, so write it in words"
        ));
    }
    Ok(s.clone())
}

fn answer(v: &Value, at: &str) -> Result<Answer, String> {
    match v {
        Value::Str(s) if s == "use" => Ok(Answer::Use),
        Value::Str(s) if s == "not-needed" => Ok(Answer::NotNeeded),
        Value::Obj(o) if o.contains_key("unsupported") => {
            obj(v, at, &["unsupported", "reason"])?;
            if o.get("unsupported") != Some(&Value::Bool(true)) {
                return Err(format!("{at}.unsupported: expected true"));
            }
            Ok(Answer::Unsupported {
                reason: secret_text(o.get("reason"), &format!("{at}.reason"))?,
            })
        }
        _ => Err(format!(
            "{at}: expected \"use\", \"not-needed\" or {{\"unsupported\": true, \"reason\"}}"
        )),
    }
}

fn secret(v: &Value, at: &str, copies: &[String]) -> Result<Secret, Vec<String>> {
    if let Value::Obj(o) = v
        && let Some(k) = o.keys().find(|k| VALUE_KEYS.contains(&k.as_str()))
    {
        return Err(vec![format!(
            "{at}.{k}: the manifest names secrets and never holds a value; set the value on each host that uses it"
        )]);
    }
    let o = obj(v, at, &["purpose", "on"]).map_err(|e| vec![e])?;
    let mut errs = Vec::new();
    let purpose = secret_text(o.get("purpose"), &format!("{at}.purpose")).unwrap_or_else(|e| {
        errs.push(e);
        String::new()
    });
    let mut on = BTreeMap::new();
    match o.get("on") {
        Some(Value::Obj(m)) => {
            for (copy, av) in m {
                if !copies.contains(copy) {
                    errs.push(format!("{at}.on.{copy}: not one of the copies"));
                    continue;
                }
                match answer(av, &format!("{at}.on.{copy}")) {
                    Ok(a) => {
                        on.insert(copy.clone(), a);
                    }
                    Err(e) => errs.push(e),
                }
            }
        }
        _ => errs.push(format!("{at}.on: expected an object")),
    }
    if errs.is_empty() {
        for c in copies {
            if !on.contains_key(c) {
                errs.push(format!(
                    "{at}.on: says nothing about copy {c:?}; give use, not-needed or unsupported with a reason"
                ));
            }
        }
        if !on.is_empty() && !on.values().any(|a| *a == Answer::Use) {
            errs.push(format!(
                "{at}: no copy uses the secret, so it is unused; remove it or give one copy use"
            ));
        }
    }
    if errs.is_empty() {
        Ok(Secret { purpose, on })
    } else {
        Err(errs)
    }
}

/// A feature's `secrets`: distinct names of secrets the manifest declares.
fn feature_secrets(
    v: Option<&Value>,
    at: &str,
    declared: &BTreeMap<String, Value>,
) -> Result<Vec<String>, Vec<String>> {
    let Some(v) = v else {
        return Ok(Vec::new());
    };
    let at = format!("{at}.secrets");
    let Value::Arr(a) = v else {
        return Err(vec![format!("{at}: expected a list of secret names")]);
    };
    let mut errs = Vec::new();
    let mut names: Vec<String> = Vec::new();
    for (n, s) in a.iter().enumerate() {
        match s {
            Value::Str(s) if valid_secret_name(s) => {
                if names.contains(s) {
                    errs.push(format!("{at}[{n}]: {s:?} is listed twice"));
                } else if !declared.contains_key(s) {
                    errs.push(format!(
                        "{at}[{n}]: {s:?} is not declared in secrets; declare it with a purpose and an answer for every copy"
                    ));
                } else {
                    names.push(s.clone());
                }
            }
            _ => errs.push(format!(
                "{at}[{n}]: not a secret name (A-Z, 0-9 and _, starting with a letter, up to 64)"
            )),
        }
    }
    if errs.is_empty() {
        Ok(names)
    } else {
        Err(errs)
    }
}

/// The most connector servers one copy may use, over all its features.
pub const MAX_SERVERS: usize = 8;
/// The most distinct tools one copy may use on one server.
pub const MAX_TOOLS: usize = 32;
/// The longest tool name.
pub const MAX_TOOL_NAME: usize = 64;

/// A connector server's display name: 1 to 64 letters, digits, spaces,
/// `.`, `_` and `-`, starting and ending with a letter or digit.
pub fn valid_server(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && b.len() <= 64
        && b[0].is_ascii_alphanumeric()
        && b[b.len() - 1].is_ascii_alphanumeric()
        && b.iter()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b' ' | b'.' | b'_' | b'-'))
}

/// A connector tool's name: 1 to 64 letters, digits, `_` and `-`.
pub fn valid_connector_tool(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= MAX_TOOL_NAME
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}

/// The abilities one copy uses, with every connector server's tools merged.
/// This is what the core sends an adapter in `abilities`, and what `plan`
/// shows as the grant of a publish.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Uses {
    abilities: BTreeSet<Ability>,
    servers: BTreeMap<String, BTreeSet<String>>,
}

impl Uses {
    pub fn abilities(&self) -> &BTreeSet<Ability> {
        &self.abilities
    }
    pub fn servers(&self) -> &BTreeMap<String, BTreeSet<String>> {
        &self.servers
    }
    pub fn is_empty(&self) -> bool {
        self.abilities.is_empty()
    }

    fn check(&self) -> Result<(), String> {
        if self.servers.len() > MAX_SERVERS {
            return Err(format!(
                "names {} connector servers; at most {MAX_SERVERS}",
                self.servers.len()
            ));
        }
        for (server, tools) in &self.servers {
            if tools.len() > MAX_TOOLS {
                return Err(format!(
                    "names {} tools of connector server {server:?}; at most {MAX_TOOLS}",
                    tools.len()
                ));
            }
        }
        Ok(())
    }

    /// `{"ai": {}, "connectors": {"servers": [{"server": S, "tools": [...]}]}}`,
    /// servers and tools sorted.
    pub fn to_value(&self) -> Value {
        let mut o = BTreeMap::new();
        for a in &self.abilities {
            let v = if *a == Ability::Connectors {
                let servers = self
                    .servers
                    .iter()
                    .map(|(s, tools)| {
                        let mut so = BTreeMap::new();
                        so.insert("server".to_string(), Value::Str(s.clone()));
                        so.insert(
                            "tools".to_string(),
                            Value::Arr(tools.iter().map(|t| Value::Str(t.clone())).collect()),
                        );
                        Value::Obj(so)
                    })
                    .collect();
                let mut c = BTreeMap::new();
                c.insert("servers".to_string(), Value::Arr(servers));
                Value::Obj(c)
            } else {
                Value::Obj(BTreeMap::new())
            };
            o.insert(a.name().to_string(), v);
        }
        Value::Obj(o)
    }

    /// Read an `abilities` object from a request, strictly: known names,
    /// `{}` for every ability but `connectors`, and a bounded, valid list of
    /// distinct servers and tools for `connectors`.
    pub fn from_value(v: &Value) -> Result<Uses, String> {
        let Value::Obj(o) = v else {
            return Err("abilities is not an object".into());
        };
        let mut u = Uses::default();
        for (k, x) in o {
            let Some(a) = Ability::from_name(k) else {
                return Err(format!(
                    "abilities names {:?}, which is not one of {}",
                    crate::text::printable(&k.chars().take(40).collect::<String>()),
                    Ability::names()
                ));
            };
            let Value::Obj(opts) = x else {
                return Err(format!("abilities.{k} is not an object"));
            };
            if a != Ability::Connectors {
                if !opts.is_empty() {
                    return Err(format!("abilities.{k} takes no options"));
                }
            } else {
                if opts.len() != 1 {
                    return Err("abilities.connectors must hold exactly servers".into());
                }
                let Some(Value::Arr(list)) = opts.get("servers") else {
                    return Err("abilities.connectors.servers is not a list".into());
                };
                if list.is_empty() || list.len() > MAX_SERVERS {
                    return Err(format!(
                        "abilities.connectors.servers must hold 1 to {MAX_SERVERS} servers"
                    ));
                }
                for sv in list {
                    let Value::Obj(so) = sv else {
                        return Err("a connector server is not an object".into());
                    };
                    if so.len() != 2 {
                        return Err("a connector server must hold exactly server and tools".into());
                    }
                    let server = match so.get("server") {
                        Some(Value::Str(s)) if valid_server(s) => s.clone(),
                        _ => return Err("a connector server's name is not a server name".into()),
                    };
                    let Some(Value::Arr(tools)) = so.get("tools") else {
                        return Err(format!("connector server {server:?} has no tools list"));
                    };
                    if tools.is_empty() || tools.len() > MAX_TOOLS {
                        return Err(format!(
                            "connector server {server:?} must name 1 to {MAX_TOOLS} tools"
                        ));
                    }
                    let mut set = BTreeSet::new();
                    for t in tools {
                        match t {
                            Value::Str(t) if valid_connector_tool(t) => {
                                if !set.insert(t.clone()) {
                                    return Err(format!(
                                        "connector server {server:?} names the tool {t:?} twice"
                                    ));
                                }
                            }
                            _ => {
                                return Err(format!(
                                    "connector server {server:?} names a tool that is not a tool name"
                                ));
                            }
                        }
                    }
                    if u.servers.insert(server.clone(), set).is_some() {
                        return Err(format!("connector server {server:?} is listed twice"));
                    }
                }
            }
            u.abilities.insert(a);
        }
        Ok(u)
    }

    /// The grant in words: `ai, speech` or
    /// `connectors: Calendar (create_event, list_events)`; `none` when empty.
    pub fn text(&self) -> String {
        if self.abilities.is_empty() {
            return "none".into();
        }
        self.abilities
            .iter()
            .map(|a| {
                if *a == Ability::Connectors {
                    let servers: Vec<String> = self
                        .servers
                        .iter()
                        .map(|(s, t)| {
                            format!("{s} ({})", t.iter().cloned().collect::<Vec<_>>().join(", "))
                        })
                        .collect();
                    format!("connectors: {}", servers.join("; "))
                } else {
                    a.name().to_string()
                }
            })
            .collect::<Vec<_>>()
            .join(", ")
    }
}

impl Manifest {
    /// The abilities `copy` uses: every feature whose entry on it is `use`.
    pub fn uses(&self, copy: &str) -> Uses {
        let mut u = Uses::default();
        for f in self.features.values() {
            if f.on.get(copy) != Some(&Entry::Use) {
                continue;
            }
            u.abilities.insert(f.ability);
            if let Some(c) = &f.connector {
                u.servers
                    .entry(c.server.clone())
                    .or_default()
                    .extend(c.tools.iter().cloned());
            }
        }
        u
    }
}

/// A name that may become part of a path or an argument.
pub fn valid_name(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && b.len() <= 64
        && b[0].is_ascii_lowercase()
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-' || *c == b'_')
}

fn obj<'a>(v: &'a Value, at: &str, keys: &[&str]) -> Result<&'a BTreeMap<String, Value>, String> {
    let Value::Obj(o) = v else {
        return Err(format!("{at}: expected an object"));
    };
    if let Some(k) = o.keys().find(|k| !keys.contains(&k.as_str())) {
        return Err(format!("{at}: unknown key {k:?}"));
    }
    Ok(o)
}

fn string(v: Option<&Value>, at: &str) -> Result<String, String> {
    match v {
        Some(Value::Str(s)) if !s.trim().is_empty() => Ok(s.clone()),
        _ => Err(format!("{at}: expected a non-empty string")),
    }
}

fn name(v: Option<&Value>, at: &str) -> Result<String, String> {
    let s = string(v, at)?;
    if valid_name(&s) {
        Ok(s)
    } else {
        Err(format!(
            "{at}: {s:?} is not a name (a-z, 0-9, - and _, up to 64)"
        ))
    }
}

fn int(v: Option<&Value>, at: &str) -> Result<Option<i64>, String> {
    match v {
        None => Ok(None),
        Some(Value::Int(n)) => Ok(Some(*n)),
        _ => Err(format!("{at}: expected an integer")),
    }
}

fn field(v: &Value, at: &str) -> Result<Field, String> {
    let o = obj(
        v,
        at,
        &[
            "type",
            "required",
            "max",
            "min",
            "pattern",
            "max_bytes",
            "types",
        ],
    )?;
    let ty_name = string(o.get("type"), &format!("{at}.type"))?;
    if ty_name != "image" && ty_name != "file" && o.contains_key("max_bytes") {
        return Err(format!("{at}: max_bytes applies to image and file fields"));
    }
    if ty_name != "file" && o.contains_key("types") {
        return Err(format!("{at}: types applies to file fields"));
    }
    let required = match o.get("required") {
        None => false,
        Some(Value::Bool(b)) => *b,
        _ => return Err(format!("{at}.required: expected true or false")),
    };
    let ty = match ty_name.as_str() {
        "text" => {
            if o.contains_key("min") {
                return Err(format!("{at}: min applies to int fields"));
            }
            let max = int(o.get("max"), &format!("{at}.max"))?
                .map(|n| usize::try_from(n).map_err(|_| format!("{at}.max: must be positive")))
                .transpose()?;
            let pattern = match o.get("pattern") {
                None => None,
                Some(Value::Str(p)) => Some(Pattern::parse(p).map_err(|e| format!("{at}.{e}"))?),
                _ => return Err(format!("{at}.pattern: expected a string")),
            };
            Type::Text { max, pattern }
        }
        "int" => {
            if o.contains_key("pattern") {
                return Err(format!("{at}: pattern applies to text fields"));
            }
            Type::Int {
                min: int(o.get("min"), at)?,
                max: int(o.get("max"), at)?,
            }
        }
        "bool" => {
            if o.len() > 2 || (o.len() == 2 && !o.contains_key("required")) {
                return Err(format!("{at}: a bool field takes only type and required"));
            }
            Type::Bool
        }
        "image" => {
            if let Some(k) = ["max", "min", "pattern"]
                .iter()
                .find(|k| o.contains_key(**k))
            {
                return Err(format!(
                    "{at}: an image field takes only type, required and max_bytes, not {k}"
                ));
            }
            let max_bytes = match int(o.get("max_bytes"), &format!("{at}.max_bytes"))? {
                None => IMAGE_MAX_BYTES_DEFAULT,
                Some(n) if n >= 1 && n <= IMAGE_MAX_BYTES_CAP as i64 => n as usize,
                Some(n) => {
                    return Err(format!(
                        "{at}.max_bytes: {n} is outside 1 to {IMAGE_MAX_BYTES_CAP}"
                    ));
                }
            };
            Type::Image { max_bytes }
        }
        "file" => {
            if let Some(k) = ["max", "min", "pattern"]
                .iter()
                .find(|k| o.contains_key(**k))
            {
                return Err(format!(
                    "{at}: a file field takes only type, required, types and max_bytes, not {k}"
                ));
            }
            let mut types = Vec::new();
            match o.get("types") {
                Some(Value::Arr(a)) if !a.is_empty() => {
                    for t in a {
                        let Value::Str(t) = t else {
                            return Err(format!("{at}.types: holds something other than a name"));
                        };
                        match FileType::from_name(t) {
                            Some(ft) if types.contains(&ft) => {
                                return Err(format!("{at}.types: {t:?} is listed twice"));
                            }
                            Some(ft) => types.push(ft),
                            None => {
                                return Err(format!(
                                    "{at}.types: {:?} is not one of pdf, mp3, mp4 and wav; an image takes an image field",
                                    t.chars().take(40).collect::<String>()
                                ));
                            }
                        }
                    }
                }
                _ => {
                    return Err(format!(
                        "{at}.types: expected a list of one or more of pdf, mp3, mp4 and wav"
                    ));
                }
            }
            types.sort();
            let max_bytes = match int(o.get("max_bytes"), &format!("{at}.max_bytes"))? {
                None => FILE_MAX_BYTES_DEFAULT,
                Some(n) if n >= 1 && n <= FILE_MAX_BYTES_CAP as i64 => n as usize,
                Some(n) => {
                    return Err(format!(
                        "{at}.max_bytes: {n} is outside 1 to {FILE_MAX_BYTES_CAP}"
                    ));
                }
            };
            Type::File { types, max_bytes }
        }
        t => {
            return Err(format!(
                "{at}.type: {t:?} is not text, int, bool, image or file"
            ));
        }
    };
    Ok(Field { ty, required })
}

fn access(v: &Value, at: &str) -> Result<Access, String> {
    match v {
        Value::Str(s) if s == "write" => Ok(Access::Write),
        Value::Obj(o) if o.contains_key("form") => {
            obj(v, at, &["form"])?;
            Ok(Access::Form {
                template: name(o.get("form"), &format!("{at}.form"))?,
            })
        }
        Value::Obj(o) if o.contains_key("link") => {
            obj(v, at, &["link", "reason"])?;
            Ok(Access::Link {
                to: name(o.get("link"), &format!("{at}.link"))?,
                reason: string(o.get("reason"), &format!("{at}.reason"))?,
            })
        }
        Value::Obj(o) if o.contains_key("none") => {
            obj(v, at, &["none", "reason"])?;
            if o.get("none") != Some(&Value::Bool(true)) {
                return Err(format!("{at}.none: expected true"));
            }
            Ok(Access::None {
                reason: string(o.get("reason"), &format!("{at}.reason"))?,
            })
        }
        _ => Err(format!(
            "{at}: expected \"write\", {{\"form\"}}, {{\"link\", \"reason\"}} or {{\"none\": true, \"reason\"}}"
        )),
    }
}

pub fn parse(v: &Value) -> Result<Manifest, Vec<String>> {
    let mut errs = Vec::new();
    let top = match obj(
        v,
        "manifest",
        &[
            "site",
            "schema",
            "copies",
            "collections",
            "features",
            "secrets",
            "media",
            "data",
        ],
    ) {
        Ok(o) => o,
        Err(e) => return Err(vec![e]),
    };
    let site = name(top.get("site"), "site").unwrap_or_else(|e| {
        errs.push(e);
        String::new()
    });
    let schema = match top.get("schema") {
        None => 1,
        Some(Value::Int(n)) if *n > 0 => *n as u64,
        Some(_) => {
            errs.push("schema: expected a positive integer".into());
            1
        }
    };
    let mut copies = Vec::new();
    match top.get("copies") {
        Some(Value::Arr(a)) if !a.is_empty() => {
            for (n, c) in a.iter().enumerate() {
                match name(Some(c), &format!("copies[{n}]")) {
                    Ok(c) if c == GIT_ORIGIN => errs.push(format!("copies[{n}]: {GIT_ORIGIN:?} is the origin of rows written in git, not a copy")),
                    Ok(c) if copies.contains(&c) => errs.push(format!("copies[{n}]: {c:?} is listed twice")),
                    Ok(c) => copies.push(c),
                    Err(e) => errs.push(e),
                }
            }
        }
        _ => errs.push("copies: expected a non-empty list".into()),
    }
    let media = match top.get("media") {
        None => None,
        Some(v) => match obj(v, "media", &["store"]) {
            Ok(o) => match name(o.get("store"), "media.store") {
                Ok(store) => Some(Media { store }),
                Err(e) => {
                    errs.push(e);
                    None
                }
            },
            Err(e) => {
                errs.push(e);
                None
            }
        },
    };
    let mut collections = BTreeMap::new();
    let Some(Value::Obj(cols)) = top.get("collections") else {
        errs.push("collections: expected an object".into());
        return Err(errs);
    };
    for (cname, cv) in cols {
        let at = format!("collections.{cname}");
        if !valid_name(cname) {
            errs.push(format!("{at}: not a name"));
            continue;
        }
        match collection(cv, &at, &copies) {
            Ok(c) => {
                // A file field's value names an object only a media store
                // keeps; without one it would have to enter git.
                if top.get("media").is_none()
                    && let Some((f, _)) = c
                        .fields
                        .iter()
                        .find(|(_, f)| matches!(f.ty, Type::File { .. }))
                {
                    errs.push(format!(
                        "{at}.fields.{f}: a file field needs media, a store that keeps its files outside git"
                    ));
                }
                collections.insert(cname.clone(), c);
            }
            Err(mut e) => errs.append(&mut e),
        }
    }
    let empty = BTreeMap::new();
    let declared = match top.get("secrets") {
        Some(Value::Obj(o)) => o,
        _ => &empty,
    };
    let mut secrets = BTreeMap::new();
    match top.get("secrets") {
        None => {}
        Some(Value::Obj(ss)) => {
            for (sname, sv) in ss {
                let at = format!("secrets.{sname}");
                if !valid_secret_name(sname) || looks_like_value(sname) {
                    errs.push(
                        "secrets: a name must be A-Z, 0-9 and _, start with a letter, be at most 64 characters, and not look like a value".into());
                    continue;
                }
                match secret(sv, &at, &copies) {
                    Ok(s) => {
                        secrets.insert(sname.clone(), s);
                    }
                    Err(mut e) => errs.append(&mut e),
                }
            }
        }
        Some(_) => errs.push("secrets: expected an object".into()),
    }
    let mut features = BTreeMap::new();
    match top.get("features") {
        None => {}
        Some(Value::Obj(fs)) => {
            for (fname, fv) in fs {
                let at = format!("features.{fname}");
                if !valid_name(fname) {
                    errs.push(format!(
                        "{at}: {fname:?} is not a name (a-z, 0-9, - and _, up to 64)"
                    ));
                    continue;
                }
                if cols.contains_key(fname) {
                    errs.push(format!(
                        "{at}: a collection has the same name; give the feature another"
                    ));
                    continue;
                }
                match feature(fv, &at, &copies, declared) {
                    Ok(f) => {
                        features.insert(fname.clone(), f);
                    }
                    Err(mut e) => errs.append(&mut e),
                }
            }
        }
        Some(_) => errs.push("features: expected an object".into()),
    }
    let data = match top.get("data") {
        None => None,
        Some(v) => match data(v) {
            Ok(d) => Some(d),
            Err(e) => {
                errs.push(e);
                None
            }
        },
    };
    if !top.contains_key("data") {
        for (name, c) in &collections {
            if c.publish {
                errs.push(format!(
                    "collections.{name}.publish: allowed only in a site with data, whose collections are private unless they say publish; this site's rows are in its own data/ folder, which every build already reads"
                ));
            }
        }
    }
    let manifest = Manifest {
        site,
        schema,
        copies,
        collections,
        features,
        secrets,
        media,
        data,
    };
    for (fname, f) in &manifest.features {
        for sname in &f.secrets {
            let Some(s) = manifest.secrets.get(sname) else {
                continue;
            };
            for (copy, e) in &f.on {
                if *e == Entry::Use && matches!(s.on.get(copy), Some(Answer::Unsupported { .. })) {
                    errs.push(format!(
                        "features.{fname}.on.{copy}: uses the feature, but its secret {sname:?} is unsupported on {copy:?}; give the feature link or none with a reason there"
                    ));
                }
            }
        }
    }
    for c in &manifest.copies {
        if let Err(e) = manifest.uses(c).check() {
            errs.push(format!(
                "features: the connectors features copy {c:?} uses together {e}"
            ));
        }
    }
    if errs.is_empty() {
        Ok(manifest)
    } else {
        Err(errs)
    }
}

fn entry(v: &Value, at: &str) -> Result<Entry, String> {
    match v {
        Value::Str(s) if s == "use" => Ok(Entry::Use),
        Value::Obj(o) if o.contains_key("form") => Err(format!(
            "{at}: a form sends a row, not a feature call; give use, link or none"
        )),
        Value::Obj(o) if o.contains_key("use") => {
            Err(format!("{at}: an entry takes no options; write \"use\""))
        }
        Value::Obj(o) if o.contains_key("link") => {
            obj(v, at, &["link", "reason"])?;
            Ok(Entry::Link {
                to: name(o.get("link"), &format!("{at}.link"))?,
                reason: string(o.get("reason"), &format!("{at}.reason"))?,
            })
        }
        Value::Obj(o) if o.contains_key("none") => {
            obj(v, at, &["none", "reason"])?;
            if o.get("none") != Some(&Value::Bool(true)) {
                return Err(format!("{at}.none: expected true"));
            }
            Ok(Entry::None {
                reason: string(o.get("reason"), &format!("{at}.reason"))?,
            })
        }
        _ => Err(format!(
            "{at}: expected \"use\", {{\"link\", \"reason\"}} or {{\"none\": true, \"reason\"}}"
        )),
    }
}

fn connector(v: Option<&Value>, at: &str) -> Result<Connector, Vec<String>> {
    let Some(v) = v else {
        return Err(vec![format!(
            "{at}: a connectors feature needs connector, with server and tools"
        )]);
    };
    let at = format!("{at}.connector");
    let o = obj(v, &at, &["server", "tools"]).map_err(|e| vec![e])?;
    let mut errs = Vec::new();
    let server = match o.get("server") {
        Some(Value::Str(s)) if valid_server(s) => s.clone(),
        _ => {
            errs.push(format!(
                "{at}.server: expected a server name of 1 to 64 letters, digits, spaces, . _ and -, starting and ending with a letter or digit"
            ));
            String::new()
        }
    };
    let mut tools: Vec<String> = Vec::new();
    match o.get("tools") {
        Some(Value::Arr(a)) if !a.is_empty() && a.len() <= MAX_TOOLS => {
            for (n, t) in a.iter().enumerate() {
                match t {
                    Value::Str(t) if valid_connector_tool(t) => {
                        if tools.contains(t) {
                            errs.push(format!("{at}.tools[{n}]: {t:?} is listed twice"));
                        } else {
                            tools.push(t.clone());
                        }
                    }
                    _ => errs.push(format!(
                        "{at}.tools[{n}]: not a tool name (letters, digits, _ and -, up to {MAX_TOOL_NAME})"
                    )),
                }
            }
        }
        _ => errs.push(format!(
            "{at}.tools: expected a list of 1 to {MAX_TOOLS} tool names"
        )),
    }
    if errs.is_empty() {
        Ok(Connector { server, tools })
    } else {
        Err(errs)
    }
}

fn feature(
    v: &Value,
    at: &str,
    copies: &[String],
    declared: &BTreeMap<String, Value>,
) -> Result<Feature, Vec<String>> {
    let o = obj(v, at, &["needs", "connector", "secrets", "on"]).map_err(|e| vec![e])?;
    let mut errs = Vec::new();
    let secrets = feature_secrets(o.get("secrets"), at, declared).unwrap_or_else(|mut e| {
        errs.append(&mut e);
        Vec::new()
    });
    let ability = match o.get("needs") {
        Some(Value::Str(s)) => match Ability::from_name(s) {
            Some(a) => Some(a),
            None => {
                errs.push(format!(
                    "{at}.needs: {:?} is not an ability; the abilities are {}",
                    s.chars().take(40).collect::<String>(),
                    Ability::names()
                ));
                None
            }
        },
        _ => {
            errs.push(format!(
                "{at}.needs: expected one ability: {}",
                Ability::names()
            ));
            None
        }
    };
    let connector = match ability {
        Some(Ability::Connectors) => match connector(o.get("connector"), at) {
            Ok(c) => Some(c),
            Err(mut e) => {
                errs.append(&mut e);
                None
            }
        },
        Some(_) if o.contains_key("connector") => {
            errs.push(format!(
                "{at}.connector: only a connectors feature names a connector"
            ));
            None
        }
        _ => None,
    };
    let mut on = BTreeMap::new();
    match o.get("on") {
        Some(Value::Obj(m)) => {
            for (copy, ev) in m {
                if !copies.contains(copy) {
                    errs.push(format!("{at}.on.{copy}: not one of the copies"));
                    continue;
                }
                match entry(ev, &format!("{at}.on.{copy}")) {
                    Ok(e) => {
                        on.insert(copy.clone(), e);
                    }
                    Err(e) => errs.push(e),
                }
            }
        }
        _ => errs.push(format!("{at}.on: expected an object")),
    }
    if errs.is_empty() {
        for c in copies {
            if !on.contains_key(c) {
                errs.push(format!(
                    "{at}.on: says nothing about copy {c:?}; give use, link or none with a reason"
                ));
            }
        }
        for (copy, e) in &on {
            match e {
                Entry::Link { to, .. } if to == copy => {
                    errs.push(format!("{at}.on.{copy}: links to itself"))
                }
                Entry::Link { to, .. } if on.get(to) != Some(&Entry::Use) => errs.push(format!(
                    "{at}.on.{copy}: links to {to:?}, which does not use the feature"
                )),
                _ => {}
            }
        }
        if !on.is_empty() && !on.values().any(|e| *e == Entry::Use) {
            errs.push(format!(
                "{at}: no copy uses the feature, so it is unused; remove it or give one copy use"
            ));
        }
    }
    match (errs.is_empty(), ability) {
        (true, Some(ability)) => Ok(Feature {
            ability,
            connector,
            secrets,
            on,
        }),
        _ => Err(errs),
    }
}

fn collection(v: &Value, at: &str, copies: &[String]) -> Result<Collection, Vec<String>> {
    let o = obj(
        v,
        at,
        &["kind", "reach", "target", "fields", "on", "publish"],
    )
    .map_err(|e| vec![e])?;
    let mut errs = Vec::new();
    let publish = match o.get("publish") {
        None => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => {
            errs.push(format!("{at}.publish: expected true or false"));
            false
        }
    };
    let kind = match o.get("kind") {
        Some(Value::Str(s)) if s == "append" => Kind::Append,
        Some(Value::Str(s)) if s == "state" => Kind::State,
        _ => {
            errs.push(format!("{at}.kind: expected \"append\" or \"state\""));
            Kind::Append
        }
    };
    let reach = match o.get("reach") {
        Some(Value::Str(s)) if s == "git" => Reach::Git,
        Some(Value::Str(s)) if s == "host" => Reach::HostOnly,
        _ => {
            errs.push(format!("{at}.reach: expected \"git\" or \"host\""));
            Reach::Git
        }
    };
    let mut fields = Vec::new();
    match o.get("fields") {
        Some(Value::Obj(fs)) if !fs.is_empty() => {
            for (fname, fv) in fs {
                let fat = format!("{at}.fields.{fname}");
                if !valid_name(fname) {
                    errs.push(format!("{fat}: not a name"));
                } else if RESERVED.contains(&fname.as_str()) {
                    errs.push(format!(
                        "{fat}: {fname:?} is stamped by the merge and cannot be a field"
                    ));
                } else {
                    match field(fv, &fat) {
                        Ok(f) => fields.push((fname.clone(), f)),
                        Err(e) => errs.push(e),
                    }
                }
            }
        }
        _ => errs.push(format!("{at}.fields: expected a non-empty object")),
    }
    let target = match o.get("target") {
        None => None,
        Some(t) => match name(Some(t), &format!("{at}.target")) {
            Ok(t) if fields.iter().any(|(f, _)| *f == t) => Some(t),
            Ok(t) => {
                errs.push(format!("{at}.target: {t:?} is not one of the fields"));
                None
            }
            Err(e) => {
                errs.push(e);
                None
            }
        },
    };
    let mut on = BTreeMap::new();
    match o.get("on") {
        Some(Value::Obj(m)) => {
            for (host, av) in m {
                if !copies.contains(host) {
                    errs.push(format!("{at}.on.{host}: not one of the copies"));
                    continue;
                }
                match access(av, &format!("{at}.on.{host}")) {
                    Ok(a) => {
                        on.insert(host.clone(), a);
                    }
                    Err(e) => errs.push(e),
                }
            }
        }
        _ => errs.push(format!("{at}.on: expected an object")),
    }
    for c in copies {
        if !on.contains_key(c) {
            errs.push(format!("{at}.on: says nothing about copy {c:?}; give write, form, link or none with a reason"));
        }
    }
    for (host, a) in &on {
        match a {
            Access::Link { to, .. } if to == host => errs.push(format!("{at}.on.{host}: links to itself")),
            Access::Link { to, .. } if on.get(to) != Some(&Access::Write) => {
                errs.push(format!("{at}.on.{host}: links to {to:?}, where a reader cannot write"))
            }
            Access::Form { .. } if kind == Kind::State => {
                errs.push(format!("{at}.on.{host}: a form can add a row but cannot change or take one back, so a state collection cannot use one"))
            }
            _ => {}
        }
    }
    let upload = fields.iter().find(|(_, f)| f.ty.is_upload()).map(|(n, f)| {
        (
            n.clone(),
            if matches!(f.ty, Type::Image { .. }) {
                "image"
            } else {
                "file"
            },
        )
    });
    if let Some((img, what)) = &upload {
        if reach == Reach::HostOnly {
            errs.push(format!(
                "{at}.fields.{img}: an {what} field brings files in from the host, so a collection with reach \"host\" cannot hold one"
            ));
        }
        for (host, a) in &on {
            if let Access::Form { .. } = a {
                errs.push(format!(
                    "{at}.on.{host}: a form cannot carry the file for {what} field {img:?}; use write, link or none"
                ));
            }
        }
    }
    if errs.is_empty() {
        Ok(Collection {
            kind,
            reach,
            target,
            fields,
            on,
            publish,
        })
    } else {
        Err(errs)
    }
}
