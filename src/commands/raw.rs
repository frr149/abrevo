//! `abrevo raw GET <path>`: the escape hatch. GET only, size-capped.

use super::{Ctx, Printed};
use crate::client::Query;
use crate::error::{Failure, Result};
use crate::output::{self, Mode};

/// Normalises `https://api.brevo.com/v3/x?a=1`, `/v3/x`, `x` → (`/x`, [a=1]).
pub fn normalise_path(raw: &str) -> Result<(String, Query)> {
    let mut p = raw.trim();
    for prefix in [
        "https://api.brevo.com",
        "http://api.brevo.com",
        "api.brevo.com",
    ] {
        if let Some(rest) = p.strip_prefix(prefix) {
            p = rest;
        }
    }
    if p.starts_with("http://") || p.starts_with("https://") {
        return Err(Failure::usage(format!("{raw:?} is not a Brevo API path"))
            .hint("pass a path such as /contacts/lists"));
    }
    let (path, qs) = p.split_once('?').unwrap_or((p, ""));
    let path = path.trim_start_matches('/');
    let path = path
        .strip_prefix("v3/")
        .unwrap_or(if path == "v3" { "" } else { path });
    if path.is_empty() {
        return Err(
            Failure::usage("empty API path").hint("example: abrevo raw GET /contacts/lists")
        );
    }
    let mut query = Query::new();
    for pair in qs.split('&').filter(|s| !s.is_empty()) {
        query.push(kv(pair)?);
    }
    Ok((format!("/{path}"), query))
}

fn kv(pair: &str) -> Result<(String, String)> {
    match pair.split_once('=') {
        Some((k, v)) if !k.is_empty() => Ok((k.to_string(), v.to_string())),
        _ => Err(
            Failure::usage(format!("query parameter {pair:?} is not key=value"))
                .hint("example: --query limit=10"),
        ),
    }
}

pub fn run(
    ctx: &Ctx<'_>,
    method: &str,
    path: &str,
    query: &[String],
    max_bytes: usize,
) -> Result<Printed> {
    if !method.eq_ignore_ascii_case("GET") {
        return Err(Failure::usage(format!(
            "method {method} is not available: abrevo is read-only and only sends GET"
        ))
        .hint("use the Brevo web app or another client for changes"));
    }
    let (path, mut q) = normalise_path(path)?;
    for pair in query {
        q.push(kv(pair)?);
    }
    let v = ctx.api.get(&path, &q)?;
    let mode = if ctx.mode == Mode::Json {
        Mode::Json
    } else {
        Mode::Pretty
    };
    let text = output::json(&v, mode);
    if max_bytes > 0 && text.len() > max_bytes {
        return Err(Failure::local(format!(
            "GET {path} returned {} bytes, over the {max_bytes}-byte ceiling; nothing was printed",
            text.len()
        ))
        .hint("narrow it with --query limit=N, use a listing or export command, or pass --max-bytes 0"));
    }
    Ok(Printed {
        stdout: text,
        stderr: format!(
            "── raw GET {path}: {} bytes of API data (JSON, unmodified)",
            output::json(&v, Mode::Json).len()
        ),
        code: 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::FakeApi;
    use proptest::prelude::*;
    use serde_json::json;

    #[test]
    fn paths_normalise() {
        assert_eq!(normalise_path("/contacts").unwrap().0, "/contacts");
        assert_eq!(normalise_path("v3/contacts").unwrap().0, "/contacts");
        let (p, q) = normalise_path("https://api.brevo.com/v3/contacts?limit=2&offset=4").unwrap();
        assert_eq!(p, "/contacts");
        assert_eq!(
            q,
            vec![("limit".into(), "2".into()), ("offset".into(), "4".into())]
        );
        assert!(normalise_path("https://example.com/x").is_err());
        assert!(normalise_path("/v3").is_err());
    }

    #[test]
    fn only_get() {
        let api = FakeApi::new();
        let a = vec!["abrevo".to_string()];
        let ctx = Ctx {
            api: &api,
            mode: Mode::Toon,
            argv: &a,
            default_limit: 50,
        };
        for m in ["POST", "put", "DELETE", "PATCH"] {
            let e = run(&ctx, m, "/contacts", &[], 0).unwrap_err();
            assert!(e.message.contains("read-only"));
        }
        assert!(api.calls.borrow().is_empty());
    }

    #[test]
    fn size_ceiling() {
        let api = FakeApi::new().route("/big", Ok(json!({"x": "y".repeat(500)})));
        let a = vec!["abrevo".to_string()];
        let ctx = Ctx {
            api: &api,
            mode: Mode::Toon,
            argv: &a,
            default_limit: 50,
        };
        let e = run(&ctx, "get", "/big", &[], 100).unwrap_err();
        assert!(e.message.contains("nothing was printed"));
        let p = run(&ctx, "GET", "/big", &[], 0).unwrap();
        assert!(p.stdout.contains("yyyy"));
    }

    proptest! {
        #[test]
        fn normalised_path_starts_with_single_slash(seg in "[a-zA-Z0-9/]{1,30}") {
            if let Ok((p, _)) = normalise_path(&seg) {
                prop_assert!(p.starts_with('/'));
                prop_assert!(!p.starts_with("//"));
                prop_assert!(!p.starts_with("/v3/"));
            }
        }
    }
}
