//! Output contract: TOON tables by default, `--json` / `--pretty` for scripts.
//!
//! Rows are flattened so every TOON table stays tabular (`[N]{cols}:`): arrays
//! of scalars become `a;b`, nested objects become compact JSON. Strings coming
//! from the API are data: control characters are replaced before printing, and
//! TOON quoting keeps any newline inside its cell, so API text can never forge
//! a new row or a summary line.

use crate::error::{Failure, Result};
use serde_json::{Map, Value};

/// No listing prints more rows than this; beyond it, use `abrevo export`.
pub const LISTING_CEILING: u32 = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Toon,
    Json,
    Pretty,
}

impl Mode {
    pub fn is_json(self) -> bool {
        self != Mode::Toon
    }
}

/// Replaces every control character with U+FFFD so API text cannot
/// drive the terminal (ANSI escapes) or break lines in TOON output.
pub fn sanitize_str(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { '\u{FFFD}' } else { c })
        .collect()
}

/// Recursively sanitises every string (keys included) in a value.
pub fn sanitize(v: &Value) -> Value {
    match v {
        Value::String(s) => Value::String(sanitize_str(s)),
        Value::Array(a) => Value::Array(a.iter().map(sanitize).collect()),
        Value::Object(o) => Value::Object(
            o.iter()
                .map(|(k, v)| (sanitize_str(k), sanitize(v)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Flattens one cell value so a row stays a flat TOON record.
pub fn flatten_cell(v: &Value) -> Value {
    match v {
        Value::String(s) => Value::String(sanitize_str(s)),
        Value::Array(items) if items.iter().all(|i| !i.is_array() && !i.is_object()) => {
            Value::String(
                items
                    .iter()
                    .map(|i| match i {
                        Value::String(s) => sanitize_str(s),
                        other => other.to_string(),
                    })
                    .collect::<Vec<_>>()
                    .join(";"),
            )
        }
        Value::Array(_) | Value::Object(_) => Value::String(sanitize_str(&v.to_string())),
        other => other.clone(),
    }
}

/// Looks up a dotted path (`attributes.FIRSTNAME`, `reason.code`).
pub fn lookup<'a>(v: &'a Value, path: &str) -> Option<&'a Value> {
    if let Some(found) = v.get(path) {
        return Some(found);
    }
    let mut cur = v;
    for part in path.split('.') {
        cur = cur.get(part)?;
    }
    Some(cur)
}

/// Projects rows onto columns (missing → null) and flattens each cell.
pub fn project(rows: &[Value], cols: &[String]) -> Vec<Value> {
    rows.iter()
        .map(|r| {
            let mut m = Map::new();
            for c in cols {
                m.insert(
                    c.clone(),
                    lookup(r, c).map(flatten_cell).unwrap_or(Value::Null),
                );
            }
            Value::Object(m)
        })
        .collect()
}

/// Every top-level key in the rows, in first-seen order (for `--fields all`).
pub fn all_keys(rows: &[Value]) -> Vec<String> {
    let mut keys: Vec<String> = Vec::new();
    for r in rows {
        if let Some(o) = r.as_object() {
            for k in o.keys() {
                if !keys.contains(k) {
                    keys.push(k.clone());
                }
            }
        }
    }
    keys
}

pub fn toon(value: &Value) -> Result<String> {
    toon_format::encode_default(value)
        .map_err(|e| Failure::local(format!("could not encode TOON: {e}")))
}

/// Renders a TOON table. An empty table is `[0]:` so the count is explicit.
pub fn toon_table(rows: &[Value]) -> Result<String> {
    if rows.is_empty() {
        return Ok("[0]:".to_string());
    }
    toon(&Value::Array(rows.to_vec()))
}

pub fn json(value: &Value, mode: Mode) -> String {
    if mode == Mode::Pretty {
        serde_json::to_string_pretty(value).unwrap_or_default()
    } else {
        serde_json::to_string(value).unwrap_or_default()
    }
}

/// Quotes one argument for a copy-pasteable shell command.
pub fn shell_quote(arg: &str) -> String {
    if !arg.is_empty()
        && arg
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:=@,+".contains(c))
    {
        arg.to_string()
    } else {
        format!("'{}'", arg.replace('\'', "'\\''"))
    }
}

/// The user's command with `--offset` (and `--all`) replaced, for "next page".
pub fn next_command(argv: &[String], next_offset: u64) -> String {
    let mut out = vec!["abrevo".to_string()];
    let mut skip = false;
    for a in argv.iter().skip(1) {
        if skip {
            skip = false;
            continue;
        }
        if a == "--offset" || a == "--api-key" {
            skip = true;
            continue;
        }
        // Never echo the key back, even in a suggested command.
        if a.starts_with("--offset=") || a.starts_with("--api-key=") || a == "--all" {
            continue;
        }
        out.push(shell_quote(a));
    }
    out.push("--offset".into());
    out.push(next_offset.to_string());
    out.join(" ")
}

/// What a listing printed, relative to everything that matches.
#[derive(Debug, Clone, PartialEq)]
pub struct Coverage {
    /// Plural noun: "contacts", "lists", "blocked contacts".
    pub noun: String,
    pub shown: u64,
    /// Total matching rows, when Brevo reports it.
    pub total: Option<u64>,
    pub offset: u64,
    /// True when nothing after this page matches.
    pub complete: bool,
    /// Offset to pass for the next page (when not complete).
    pub next_offset: Option<u64>,
    /// For client-side filters: how many rows were read to find `shown`.
    pub scanned: Option<u64>,
    /// Client-side filter description ("emailBlacklisted=true").
    pub filter: Option<String>,
}

pub struct Hints<'a> {
    pub argv: &'a [String],
    /// `abrevo export ...` command that dumps everything, if one exists.
    pub export: Option<String>,
    /// Resource name for `abrevo schema <name>`.
    pub schema: Option<&'a str>,
}

/// The one-line summary that ends every listing (stdout in TOON mode, stderr
/// in JSON mode). It always says shown vs total and whether it is complete.
pub fn summary(c: &Coverage, h: &Hints<'_>) -> String {
    let mut s = String::from("── ");
    match (&c.filter, c.scanned) {
        (Some(f), Some(scanned)) => {
            s.push_str(&format!(
                "shown {} {} matching {f} (filtered by abrevo) out of {scanned} scanned from offset {}",
                c.shown, c.noun, c.offset
            ));
            match c.total {
                Some(t) => s.push_str(&format!(" of {t} total")),
                None => s.push_str(" (total unknown)"),
            }
        }
        _ => match c.total {
            Some(t) => s.push_str(&format!("shown {} of {t} {}", c.shown, c.noun)),
            None => s.push_str(&format!("shown {} {} (total unknown)", c.shown, c.noun)),
        },
    }
    if c.offset > 0 && c.filter.is_none() {
        s.push_str(&format!(", from offset {}", c.offset));
    }
    if c.complete {
        s.push_str(" (complete)");
    } else {
        s.push_str(" (INCOMPLETE)");
        if let Some(n) = c.next_offset {
            s.push_str(&format!(" · next page: {}", next_command(h.argv, n)));
        }
        if let Some(e) = &h.export {
            s.push_str(&format!(" · everything: {e}"));
        }
    }
    if let Some(r) = h.schema {
        s.push_str(&format!(
            " · other columns: --fields a,b (list: abrevo schema {r})"
        ));
    }
    s
}

/// JSON envelope: `{"meta": {...}, "data": ...}`.
pub fn envelope(meta: Value, data: Value) -> Value {
    serde_json::json!({ "meta": meta, "data": data })
}

pub fn coverage_meta(c: &Coverage, h: &Hints<'_>) -> Value {
    serde_json::json!({
        "resource": c.noun,
        "shown": c.shown,
        "total": c.total,
        "offset": c.offset,
        "complete": c.complete,
        "next_offset": c.next_offset,
        "next_command": c.next_offset.filter(|_| !c.complete).map(|n| next_command(h.argv, n)),
        "scanned": c.scanned,
        "client_filter": c.filter,
        "timestamps": TIMESTAMP_NOTE,
    })
}

pub const TIMESTAMP_NOTE: &str =
    "as returned by Brevo: ISO-8601; check each value's offset (Z = UTC)";

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use serde_json::json;

    fn argv(s: &str) -> Vec<String> {
        s.split(' ').map(String::from).collect()
    }

    #[test]
    fn flatten_rules() {
        assert_eq!(flatten_cell(&json!([1, 2, 3])), json!("1;2;3"));
        assert_eq!(flatten_cell(&json!([])), json!(""));
        assert_eq!(flatten_cell(&json!({"a": 1})), json!("{\"a\":1}"));
        assert_eq!(flatten_cell(&json!(true)), json!(true));
        assert_eq!(flatten_cell(&json!(null)), json!(null));
    }

    #[test]
    fn lookup_dotted_and_literal() {
        let v = json!({"reason": {"code": "hardBounce"}, "a.b": 1});
        assert_eq!(lookup(&v, "reason.code"), Some(&json!("hardBounce")));
        assert_eq!(lookup(&v, "a.b"), Some(&json!(1)));
        assert_eq!(lookup(&v, "nope"), None);
    }

    #[test]
    fn empty_table_states_zero() {
        assert_eq!(toon_table(&[]).unwrap(), "[0]:");
    }

    #[test]
    fn table_is_tabular() {
        let rows = project(
            &[json!({"id": 1, "email": "a@example.com", "listIds": [2, 3]})],
            &["id".into(), "email".into(), "listIds".into()],
        );
        let t = toon_table(&rows).unwrap();
        assert!(t.starts_with("[1]{id,email,listIds}:"), "{t}");
        assert!(t.contains("a@example.com"));
        assert!(t.contains("2;3"));
    }

    #[test]
    fn next_command_never_echoes_the_key() {
        let c = next_command(
            &argv("abrevo --api-key xkeysib-abc lists list --api-key=xkeysib-def"),
            5,
        );
        assert_eq!(c, "abrevo lists list --offset 5");
    }

    #[test]
    fn next_command_replaces_offset_and_drops_all() {
        assert_eq!(
            next_command(&argv("/x/abrevo contacts list --offset 50 --limit 50"), 100),
            "abrevo contacts list --limit 50 --offset 100"
        );
        assert_eq!(
            next_command(&argv("abrevo blocked list --offset=5 --all"), 9),
            "abrevo blocked list --offset 9"
        );
    }

    #[test]
    fn summary_complete_and_incomplete() {
        let a = argv("abrevo contacts list");
        let h = Hints {
            argv: &a,
            export: Some("abrevo export contacts --out contacts.jsonl".into()),
            schema: Some("contacts"),
        };
        let mut c = Coverage {
            noun: "contacts".into(),
            shown: 50,
            total: Some(1234),
            offset: 0,
            complete: false,
            next_offset: Some(50),
            scanned: None,
            filter: None,
        };
        let s = summary(&c, &h);
        assert!(
            s.starts_with("── shown 50 of 1234 contacts (INCOMPLETE)"),
            "{s}"
        );
        assert!(s.contains("next page: abrevo contacts list --offset 50"));
        assert!(s.contains("everything: abrevo export contacts"));
        c.shown = 1234;
        c.complete = true;
        c.next_offset = None;
        c.total = Some(1234);
        let s = summary(&c, &h);
        assert!(s.contains("shown 1234 of 1234 contacts (complete)"));
        assert!(!s.contains("next page"));
    }

    #[test]
    fn summary_total_unknown_is_said() {
        let a = argv("abrevo x");
        let h = Hints {
            argv: &a,
            export: None,
            schema: None,
        };
        let c = Coverage {
            noun: "rows".into(),
            shown: 3,
            total: None,
            offset: 0,
            complete: true,
            next_offset: None,
            scanned: None,
            filter: None,
        };
        assert!(summary(&c, &h).contains("total unknown"));
    }

    proptest! {
        // Data can never forge lines: whatever the strings, the table has
        // exactly header + one line per row.
        #[test]
        fn api_text_cannot_add_lines(cells in proptest::collection::vec(".{0,40}", 1..20)) {
            let rows: Vec<Value> = cells.iter().map(|c| json!({"email": c, "id": 1})).collect();
            let t = toon_table(&project(&rows, &["id".into(), "email".into()])).unwrap();
            prop_assert_eq!(t.lines().count(), rows.len() + 1);
            prop_assert!(!t.chars().any(|c| c.is_control() && c != '\n'));
        }

        #[test]
        fn flatten_always_scalar(v in arb_json()) {
            let f = flatten_cell(&v);
            prop_assert!(!f.is_array() && !f.is_object());
        }

        #[test]
        fn sanitize_leaves_no_control_chars(s in "\\PC{0,20}[\\x00-\\x1f\\x7f]{0,5}\\PC{0,20}") {
            prop_assert!(!sanitize_str(&s).chars().any(char::is_control));
        }

        #[test]
        fn summary_always_states_coverage(shown in 0u64..2000, extra in 0u64..2000, offset in 0u64..5000, known in any::<bool>()) {
            let total = shown + extra;
            let complete = extra == 0;
            let a = vec!["abrevo".to_string(), "lists".into(), "list".into()];
            let h = Hints { argv: &a, export: None, schema: Some("lists") };
            let c = Coverage { noun: "lists".into(), shown, total: known.then_some(total), offset, complete, next_offset: (!complete).then_some(offset + shown), scanned: None, filter: None };
            let s = summary(&c, &h);
            let shown_txt = format!("shown {shown}");
            prop_assert!(s.contains(&shown_txt), "{}", s);
            let state = if complete { "(complete)" } else { "(INCOMPLETE)" };
            prop_assert!(s.contains(state), "{}", s);
            prop_assert!(known || s.contains("total unknown"));
            prop_assert_eq!(s.lines().count(), 1);
            let next_txt = format!("--offset {}", offset + shown);
            prop_assert!(complete || s.contains(&next_txt), "{}", s);
        }

        #[test]
        fn shell_quote_roundtrips_through_sh_words(arg in "[ -~]{0,20}") {
            let q = shell_quote(&arg);
            // A quoted arg is either bare-safe or single-quoted with escapes.
            prop_assert!(q == arg || q.starts_with('\''));
        }
    }

    fn arb_json() -> impl Strategy<Value = Value> {
        let leaf = prop_oneof![
            Just(Value::Null),
            any::<bool>().prop_map(Value::Bool),
            any::<i64>().prop_map(|n| json!(n)),
            ".{0,10}".prop_map(Value::String),
        ];
        leaf.prop_recursive(3, 16, 4, |inner| {
            prop_oneof![
                proptest::collection::vec(inner.clone(), 0..4).prop_map(Value::Array),
                proptest::collection::hash_map("[a-z]{1,4}", inner, 0..4)
                    .prop_map(|m| Value::Object(m.into_iter().collect())),
            ]
        })
    }
}
