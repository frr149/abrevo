//! doctor, whoami, account.

use super::{Ctx, Printed, identity, single};
use crate::auth::{self, KeySource};
use crate::client::{Api, ApiError};
use crate::error::{Failure, Result, exit};
use crate::output::{self, Mode};
use serde_json::{Value, json};

/// Plan types from `GET /account` (`plan[].type`), e.g. "free;sms".
pub fn plan_types(account: &Value) -> String {
    account
        .get("plan")
        .and_then(Value::as_array)
        .map(|p| {
            p.iter()
                .filter_map(|x| x.get("type").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join(";")
        })
        .unwrap_or_default()
}

/// The account without secrets: the marketing-automation tracker key is redacted.
pub fn redact_account(mut a: Value) -> Value {
    if let Some(ma) = a
        .get_mut("marketingAutomation")
        .and_then(Value::as_object_mut)
        && ma.contains_key("key")
    {
        ma.insert("key".into(), json!("[redacted]"));
    }
    a
}

pub fn account(ctx: &Ctx<'_>) -> Result<Printed> {
    let a = redact_account(ctx.api.get("/account", &[])?);
    single(
        ctx,
        "account",
        a,
        "── account: full record (marketingAutomation.key redacted)".into(),
    )
}

pub fn whoami(ctx: &Ctx<'_>, source: KeySource) -> Result<Printed> {
    let a = ctx.api.get("/account", &[])?;
    let data = json!({
        "company": a.get("companyName").cloned().unwrap_or(Value::Null),
        "login_email": a.get("email").cloned().unwrap_or(Value::Null),
        "plans": plan_types(&a),
        "key_source": source.describe(),
        "key_name": "not exposed by the Brevo API",
    });
    single(
        ctx,
        "whoami",
        data,
        "── the key is never printed; permissions per resource: abrevo doctor".into(),
    )
}

/// One read probe: (check name, path, query pairs).
pub type Probe = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
);

/// Read probes run by `doctor`, one per resource.
pub const PROBES: &[Probe] = &[
    ("read contacts", "/contacts", &[("limit", "1")]),
    ("read lists", "/contacts/lists", &[("limit", "1")]),
    ("read folders", "/contacts/folders", &[("limit", "1")]),
    ("read attributes", "/contacts/attributes", &[]),
    ("read segments", "/contacts/segments", &[("limit", "1")]),
    (
        "read blocked contacts",
        "/smtp/blockedContacts",
        &[("limit", "1")],
    ),
    (
        "read campaigns",
        "/emailCampaigns",
        &[("limit", "1"), ("excludeHtmlContent", "true")],
    ),
    ("read webhooks", "/webhooks", &[]),
    ("read senders", "/senders", &[]),
];

pub struct DoctorInput {
    pub config_desc: String,
    pub key: Result<(String, KeySource)>,
}

fn row(check: &str, status: &str, detail: impl Into<String>) -> Value {
    json!({"check": check, "status": status, "detail": output::sanitize_str(&auth::redact(&detail.into()))})
}

/// Runs every check and always prints the full table. Exit code: 0 when all
/// pass, 3 when the key/IP/permissions are the problem, 1 otherwise.
pub fn doctor(api: Option<&dyn Api>, mode: Mode, input: DoctorInput) -> Printed {
    let mut rows = vec![row("config", "info", input.config_desc)];
    let mut code = exit::OK;
    let bump = |c: i32, code: &mut i32| {
        if *code == exit::OK || c == exit::AUTH {
            *code = c;
        }
    };
    match &input.key {
        Ok((key, source)) => {
            rows.push(row(
                "api key",
                "ok",
                format!("found via {}", source.describe()),
            ));
            let shape = auth::key_shape(key);
            let st = if shape.starts_with("REST") {
                "ok"
            } else {
                "warn"
            };
            rows.push(row("key format", st, shape));
        }
        Err(e) => {
            rows.push(row(
                "api key",
                "fail",
                format!("{} ({})", e.message, e.hint.clone().unwrap_or_default()),
            ));
            bump(exit::AUTH, &mut code);
        }
    }
    if let Some(api) = api {
        match api.get("/account", &[]) {
            Ok(a) => {
                let company = a.get("companyName").and_then(Value::as_str).unwrap_or("?");
                let email = a.get("email").and_then(Value::as_str).unwrap_or("?");
                rows.push(row(
                    "account",
                    "ok",
                    format!("{company} (login {email}); plans: {}", plan_types(&a)),
                ));
                for (name, path, q) in PROBES {
                    let q: Vec<(String, String)> = q
                        .iter()
                        .map(|(k, v)| (k.to_string(), v.to_string()))
                        .collect();
                    match api.get(path, &q) {
                        Ok(_) => rows.push(row(name, "ok", format!("GET {path}"))),
                        Err(
                            e @ (ApiError::PermissionDenied { .. } | ApiError::KeyRejected { .. }),
                        ) => {
                            rows.push(row(name, "denied", e.to_string()));
                            bump(exit::AUTH, &mut code);
                        }
                        Err(e) => {
                            rows.push(row(name, "fail", e.to_string()));
                            bump(e.exit_code(), &mut code);
                        }
                    }
                }
            }
            Err(e) => {
                let status = if matches!(e, ApiError::IpNotAuthorised { .. }) {
                    "ip blocked"
                } else {
                    "fail"
                };
                rows.push(row("account", status, format!("{e}. Next: {}", e.hint())));
                rows.push(row(
                    "resource probes",
                    "skipped",
                    "GET /account failed, so no other request was made",
                ));
                bump(e.exit_code(), &mut code);
            }
        }
    }
    let count = |s: &str| rows.iter().filter(|r| r["status"] == s).count();
    let mut parts = vec![format!("{} ok", count("ok"))];
    for s in ["info", "warn", "denied", "ip blocked", "fail", "skipped"] {
        let n = count(s);
        if n > 0 {
            parts.push(format!("{n} {s}"));
        }
    }
    let verdict = if code == exit::OK {
        "all checks passed"
    } else {
        "NOT all checks passed"
    };
    let line = format!(
        "── {} checks: {} · {verdict} (exit {code})",
        rows.len(),
        parts.join(", ")
    );
    if mode.is_json() {
        let v = output::envelope(
            json!({"resource": "doctor", "exit_code": code, "summary": line.trim_start_matches("── ")}),
            Value::Array(rows),
        );
        return Printed {
            stdout: output::json(&v, mode),
            stderr: line,
            code,
        };
    }
    let table = output::toon_table(&rows).unwrap_or_else(|e| e.render());
    Printed {
        stdout: format!("{table}\n{line}"),
        stderr: String::new(),
        code,
    }
}

/// `identity` re-exported for export headers.
pub fn identity_line(api: &dyn Api) -> std::result::Result<(Value, String), Failure> {
    let id = identity(api)?;
    let line = format!(
        "{} (login {})",
        id["company"].as_str().unwrap_or("?"),
        id["email"].as_str().unwrap_or("?")
    );
    Ok((id, output::sanitize_str(&line)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::FakeApi;

    fn account_fixture() -> Value {
        json!({"companyName": "Example Ltd", "email": "owner@example.com", "plan": [{"type": "free", "credits": 300, "creditsType": "sendLimit"}, {"type": "sms", "credits": 0, "creditsType": "sendLimit"}], "marketingAutomation": {"enabled": true, "key": "abc123tracker"}, "relay": {"enabled": true, "data": {"relay": "smtp-relay.example.com", "port": 587, "userName": "owner@example.com"}}})
    }

    fn key() -> Result<(String, KeySource)> {
        Ok(("xkeysib-test".into(), KeySource::Env))
    }

    #[test]
    fn doctor_all_ok() {
        let mut api = FakeApi::with_contacts(1).route("/account", Ok(account_fixture()));
        for (_, path, _) in PROBES {
            if *path != "/contacts" {
                api = api.route(path, Ok(json!({})));
            }
        }
        let p = doctor(
            Some(&api),
            Mode::Toon,
            DoctorInput {
                config_desc: "no config file (optional)".into(),
                key: key(),
            },
        );
        assert_eq!(p.code, 0, "{}", p.stdout);
        assert!(
            p.stdout.starts_with("[13]{check,status,detail}:"),
            "{}",
            p.stdout
        );
        assert!(
            p.stdout
                .contains("Example Ltd (login owner@example.com); plans: free;sms")
        );
        assert!(p.stdout.ends_with("all checks passed (exit 0)"));
        assert!(!p.stdout.contains("xkeysib-test"));
    }

    #[test]
    fn doctor_denied_resource_is_reported_and_exits_3() {
        let api = FakeApi::with_contacts(1)
            .route("/account", Ok(account_fixture()))
            .route(
                "/webhooks",
                Err(ApiError::PermissionDenied {
                    path: "/webhooks".into(),
                    message: "permission_denied".into(),
                }),
            );
        let p = doctor(
            Some(&api),
            Mode::Toon,
            DoctorInput {
                config_desc: "x".into(),
                key: key(),
            },
        );
        assert_eq!(p.code, exit::AUTH);
        assert!(p.stdout.contains("read webhooks,denied"), "{}", p.stdout);
        assert!(p.stdout.contains("NOT all checks passed"));
    }

    #[test]
    fn doctor_ip_block_says_where_to_fix_and_stops() {
        let api = FakeApi::new().route(
            "/account",
            Err(ApiError::IpNotAuthorised {
                message: "unrecognised IP address".into(),
            }),
        );
        let p = doctor(
            Some(&api),
            Mode::Toon,
            DoctorInput {
                config_desc: "x".into(),
                key: key(),
            },
        );
        assert_eq!(p.code, exit::AUTH);
        assert!(p.stdout.contains("ip blocked"));
        assert!(p.stdout.contains("Authorised IPs"));
        assert!(p.stdout.contains("skipped"));
        assert_eq!(api.calls.borrow().len(), 1);
    }

    #[test]
    fn doctor_without_key() {
        let p = doctor(
            None,
            Mode::Toon,
            DoctorInput {
                config_desc: "x".into(),
                key: Err(Failure::new(exit::AUTH, "no Brevo API key configured")
                    .hint("export BREVO_API_KEY")),
            },
        );
        assert_eq!(p.code, exit::AUTH);
        assert!(p.stdout.contains("api key,fail"));
    }

    #[test]
    fn account_redacts_tracker_key() {
        let api = FakeApi::new().route("/account", Ok(account_fixture()));
        let a = vec!["abrevo".to_string()];
        let ctx = Ctx {
            api: &api,
            mode: Mode::Toon,
            argv: &a,
            default_limit: 50,
        };
        let p = account(&ctx).unwrap();
        assert!(!p.stdout.contains("abc123tracker"));
        assert!(p.stdout.contains("[redacted]"));
    }

    #[test]
    fn whoami_names_account_never_key() {
        let api = FakeApi::new().route("/account", Ok(account_fixture()));
        let a = vec!["abrevo".to_string()];
        let ctx = Ctx {
            api: &api,
            mode: Mode::Toon,
            argv: &a,
            default_limit: 50,
        };
        let p = whoami(&ctx, KeySource::Env).unwrap();
        assert!(p.stdout.contains("company: Example Ltd"), "{}", p.stdout);
        assert!(p.stdout.contains("BREVO_API_KEY env var"));
    }
}
