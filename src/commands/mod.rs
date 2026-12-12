//! Command implementations. Each returns a [`Printed`] (stdout, stderr, exit
//! code) so tests can assert the exact text an agent would read.

pub mod account;
pub mod contacts;
pub mod export;
pub mod listing;
pub mod raw;
pub mod schema;

use crate::client::Api;
use crate::error::Result;
use crate::output::{self, Mode};
use serde_json::{Value, json};

pub struct Ctx<'a> {
    pub api: &'a dyn Api,
    pub mode: Mode,
    pub argv: &'a [String],
    pub default_limit: u32,
}

#[derive(Debug, Default, PartialEq)]
pub struct Printed {
    pub stdout: String,
    pub stderr: String,
    pub code: i32,
}

impl Printed {
    pub fn ok(stdout: String) -> Self {
        Self {
            stdout,
            ..Default::default()
        }
    }
}

/// Which account the key belongs to: `{company, email}`. Used in `whoami`,
/// JSON metadata and export headers so an agent can tell accounts apart.
pub fn identity(api: &dyn Api) -> Result<Value> {
    let a = api.get("/account", &[])?;
    Ok(json!({
        "company": a.get("companyName").cloned().unwrap_or(Value::Null),
        "email": a.get("email").cloned().unwrap_or(Value::Null),
    }))
}

/// Identity for JSON metadata; an error becomes a visible field, not silence.
pub fn identity_meta(api: &dyn Api) -> Value {
    match identity(api) {
        Ok(v) => v,
        Err(e) => json!({ "error": e.message }),
    }
}

/// Prints one object (a `get` command): TOON object + summary line, or the
/// JSON envelope with the summary on stderr.
pub fn single(ctx: &Ctx<'_>, kind: &str, data: Value, summary: String) -> Result<Printed> {
    let clean = output::sanitize(&data);
    if ctx.mode.is_json() {
        let meta = json!({
            "resource": kind,
            "account": identity_meta(ctx.api),
            "note": summary.trim_start_matches("── "),
            "timestamps": output::TIMESTAMP_NOTE,
        });
        return Ok(Printed {
            stdout: output::json(&output::envelope(meta, data), ctx.mode),
            stderr: summary,
            code: 0,
        });
    }
    Ok(Printed::ok(format!("{}\n{summary}", output::toon(&clean)?)))
}
