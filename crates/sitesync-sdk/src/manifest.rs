//! The manifest: one file per site that declares its copies, its collections
//! and, per collection and copy, what a reader can do there. Parsing turns
//! the text into types where a link with no reason, a link to a copy that
//! cannot write, or a missing copy cannot be represented.

use crate::json::Value;
use crate::text::Pattern;
use std::collections::BTreeMap;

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
}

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
}

#[derive(Debug, Clone)]
pub struct Manifest {
    pub site: String,
    pub copies: Vec<String>,
    pub collections: BTreeMap<String, Collection>,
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
    let o = obj(v, at, &["type", "required", "max", "min", "pattern"])?;
    let required = match o.get("required") {
        None => false,
        Some(Value::Bool(b)) => *b,
        _ => return Err(format!("{at}.required: expected true or false")),
    };
    let ty = match string(o.get("type"), &format!("{at}.type"))?.as_str() {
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
        t => return Err(format!("{at}.type: {t:?} is not text, int or bool")),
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
    let top = match obj(v, "manifest", &["site", "copies", "collections"]) {
        Ok(o) => o,
        Err(e) => return Err(vec![e]),
    };
    let site = name(top.get("site"), "site").unwrap_or_else(|e| {
        errs.push(e);
        String::new()
    });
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
                collections.insert(cname.clone(), c);
            }
            Err(mut e) => errs.append(&mut e),
        }
    }
    if errs.is_empty() {
        Ok(Manifest {
            site,
            copies,
            collections,
        })
    } else {
        Err(errs)
    }
}

fn collection(v: &Value, at: &str, copies: &[String]) -> Result<Collection, Vec<String>> {
    let o = obj(v, at, &["kind", "reach", "target", "fields", "on"]).map_err(|e| vec![e])?;
    let mut errs = Vec::new();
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
    if errs.is_empty() {
        Ok(Collection {
            kind,
            reach,
            target,
            fields,
            on,
        })
    } else {
        Err(errs)
    }
}
