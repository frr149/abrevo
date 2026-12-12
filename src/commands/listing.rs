//! Generic listing (ceiling, coverage summary, --fields) and the list commands
//! that need nothing beyond it.

use super::{Ctx, Printed, identity_meta};
use crate::cli::{BlockedFilters, CampaignStatus, CampaignType, ListArgs, WebhookType};
use crate::client::Query;
use crate::error::Result;
use crate::input;
use crate::output::{self, Hints, LISTING_CEILING};
use crate::page::{self, Source, Want, Window};
use crate::resources::{self, Resource};
use clap::ValueEnum;
use serde_json::{Map, Value};

pub struct ClientFilter<'a> {
    pub keep: &'a dyn Fn(&Value) -> bool,
    pub describe: String,
}

/// Names of the account's contact attributes (for `attributes.X` checks).
pub fn attribute_names(ctx: &Ctx<'_>) -> Result<Vec<String>> {
    let resp = ctx.api.get("/contacts/attributes", &[])?;
    Ok(page::items(&resp, "attributes")
        .iter()
        .filter_map(|a| a.get("name").and_then(Value::as_str).map(String::from))
        .collect())
}

/// How a listing names its rows and which export command dumps them all.
pub struct Labels {
    pub noun: String,
    pub export: Option<String>,
}

impl Labels {
    pub fn plain(noun: &str) -> Self {
        Self {
            noun: noun.to_string(),
            export: None,
        }
    }
}

pub fn want<'a>(
    ctx: &Ctx<'_>,
    args: &ListArgs,
    filter: Option<&'a ClientFilter<'a>>,
    export: Option<&'a str>,
) -> Want<'a> {
    let limit = if args.all {
        u64::from(LISTING_CEILING)
    } else {
        u64::from(args.limit.unwrap_or(ctx.default_limit))
    };
    Want {
        offset: args.offset,
        limit,
        all: args.all,
        filter: filter.map(|f| f.keep),
        export,
    }
}

/// Fetches and renders a listing.
pub fn run(
    ctx: &Ctx<'_>,
    res: &Resource,
    src: Source<'_>,
    args: &ListArgs,
    filter: Option<&ClientFilter<'_>>,
    labels: Labels,
) -> Result<Printed> {
    // Parse --fields before any request: a typo should not cost API calls.
    let requested = match &args.fields {
        Some(f) => input::fields(f)?,
        None => None,
    };
    let all_fields = args
        .fields
        .as_deref()
        .is_some_and(|f| f.trim().eq_ignore_ascii_case("all"));
    let window = page::fetch(
        ctx.api,
        &src,
        &want(ctx, args, filter, labels.export.as_deref()),
    )?;
    render(
        ctx,
        res,
        &window,
        requested,
        all_fields,
        filter.map(|f| f.describe.clone()),
        labels,
    )
}

pub fn render(
    ctx: &Ctx<'_>,
    res: &Resource,
    window: &Window,
    requested: Option<Vec<String>>,
    all_fields: bool,
    filter: Option<String>,
    labels: Labels,
) -> Result<Printed> {
    if let Some(req) = &requested {
        let needs_attrs = res.dynamic_prefix.is_some_and(|p| {
            req.iter().any(|f| {
                f.starts_with(p) && !window.rows.iter().any(|r| output::lookup(r, f).is_some())
            })
        });
        let attrs = if needs_attrs {
            attribute_names(ctx)?
        } else {
            vec![]
        };
        input::check_fields(req, res, &window.rows, &attrs)?;
    }
    let cols: Vec<String> = match (&requested, all_fields) {
        (Some(r), _) => r.clone(),
        (None, true) => output::all_keys(&window.rows),
        (None, false) => res.default_columns.iter().map(|s| s.to_string()).collect(),
    };
    let coverage = window.coverage(&labels.noun, filter);
    let hints = Hints {
        argv: ctx.argv,
        export: labels.export,
        schema: Some(res.name),
    };
    let line = output::summary(&coverage, &hints);
    if ctx.mode.is_json() {
        let data: Vec<Value> = if requested.is_some() || all_fields {
            window
                .rows
                .iter()
                .map(|r| {
                    let mut m = Map::new();
                    for c in &cols {
                        m.insert(
                            c.clone(),
                            output::lookup(r, c).cloned().unwrap_or(Value::Null),
                        );
                    }
                    Value::Object(m)
                })
                .collect()
        } else {
            window.rows.clone()
        };
        let mut meta = output::coverage_meta(&coverage, &hints);
        meta["account"] = identity_meta(ctx.api);
        meta["requests"] = window.requests.into();
        return Ok(Printed {
            stdout: output::json(&output::envelope(meta, Value::Array(data)), ctx.mode),
            stderr: line,
            code: 0,
        });
    }
    let table = output::toon_table(&output::project(&window.rows, &cols))?;
    Ok(Printed::ok(format!("{table}\n{line}")))
}

fn simple(ctx: &Ctx<'_>, name: &str, path: &str, args: &ListArgs, query: Query) -> Result<Printed> {
    let res = resources::by_name(name);
    let src = Source {
        path: path.to_string(),
        query,
        items_key: res.items_key,
        page_max: res.page_max,
    };
    run(ctx, res, src, args, None, Labels::plain(name))
}

pub fn lists(ctx: &Ctx<'_>, args: &ListArgs) -> Result<Printed> {
    simple(ctx, "lists", "/contacts/lists", args, vec![])
}

pub fn folders(ctx: &Ctx<'_>, args: &ListArgs) -> Result<Printed> {
    simple(ctx, "folders", "/contacts/folders", args, vec![])
}

pub fn segments(ctx: &Ctx<'_>, args: &ListArgs) -> Result<Printed> {
    simple(ctx, "segments", "/contacts/segments", args, vec![])
}

pub fn attributes(ctx: &Ctx<'_>, args: &ListArgs) -> Result<Printed> {
    simple(ctx, "attributes", "/contacts/attributes", args, vec![])
}

pub fn senders(ctx: &Ctx<'_>, args: &ListArgs) -> Result<Printed> {
    simple(ctx, "senders", "/senders", args, vec![])
}

pub fn campaigns(
    ctx: &Ctx<'_>,
    args: &ListArgs,
    status: Option<CampaignStatus>,
    kind: Option<CampaignType>,
) -> Result<Printed> {
    let mut q: Query = vec![("excludeHtmlContent".into(), "true".into())];
    if let Some(s) = status {
        q.push(("status".into(), value_name(s)));
    }
    if let Some(k) = kind {
        q.push(("type".into(), value_name(k)));
    }
    simple(ctx, "campaigns", "/emailCampaigns", args, q)
}

pub fn value_name<T: ValueEnum>(v: T) -> String {
    v.to_possible_value()
        .map(|p| p.get_name().to_string())
        .unwrap_or_default()
}

/// Query for `/smtp/blockedContacts` from the shared filters.
pub fn blocked_query(f: &BlockedFilters, today: chrono::NaiveDate) -> Result<Query> {
    let mut q: Query = vec![];
    if let Some((s, u)) = input::day_range(f.since.as_deref(), f.until.as_deref(), today)? {
        q.push(("startDate".into(), s.to_string()));
        q.push(("endDate".into(), u.to_string()));
    }
    if !f.sender.is_empty() {
        q.push(("senders".into(), f.sender.join(",")));
    }
    Ok(q)
}

/// The `abrevo export blocked ...` command with the same server-side filters.
pub fn blocked_export_command(f: &BlockedFilters) -> String {
    let mut parts = vec!["abrevo export blocked".to_string()];
    if let Some(s) = &f.since {
        parts.push(format!("--since {}", output::shell_quote(s)));
    }
    if let Some(u) = &f.until {
        parts.push(format!("--until {}", output::shell_quote(u)));
    }
    for s in &f.sender {
        parts.push(format!("--sender {}", output::shell_quote(s)));
    }
    parts.push("--out blocked.jsonl".into());
    parts.join(" ")
}

pub fn blocked(
    ctx: &Ctx<'_>,
    args: &ListArgs,
    f: &BlockedFilters,
    reason: Option<&str>,
) -> Result<Printed> {
    let code = reason.map(input::reason).transpose()?;
    let res = resources::by_name("blocked");
    let src = Source {
        path: "/smtp/blockedContacts".into(),
        query: blocked_query(f, chrono::Utc::now().date_naive())?,
        items_key: res.items_key,
        page_max: res.page_max,
    };
    let keep = move |v: &Value| {
        code.is_none_or(|c| v.pointer("/reason/code").and_then(Value::as_str) == Some(c))
    };
    let filter = code.map(|c| ClientFilter {
        keep: &keep,
        describe: format!("reason.code={c}"),
    });
    run(
        ctx,
        res,
        src,
        args,
        filter.as_ref(),
        Labels {
            noun: "blocked contacts".into(),
            export: Some(blocked_export_command(f)),
        },
    )
}

pub fn webhooks(ctx: &Ctx<'_>, args: &ListArgs, kind: Option<WebhookType>) -> Result<Printed> {
    let res = resources::by_name("webhooks");
    let kinds: Vec<WebhookType> = match kind {
        Some(k) => vec![k],
        None => vec![
            WebhookType::Marketing,
            WebhookType::Transactional,
            WebhookType::Inbound,
        ],
    };
    let mut all = Vec::new();
    let mut requests = 0;
    for k in kinds {
        let name = value_name(k);
        let resp = ctx
            .api
            .get("/webhooks", &[("type".into(), name.clone())])
            .map_err(|e| {
                crate::error::Failure::from(e)
                    .context(format!("webhooks of type {name} (nothing was printed)"))
            })?;
        requests += 1;
        all.extend(page::items(&resp, "webhooks"));
    }
    let requested = match &args.fields {
        Some(f) => input::fields(f)?,
        None => None,
    };
    let all_fields = args
        .fields
        .as_deref()
        .is_some_and(|f| f.trim().eq_ignore_ascii_case("all"));
    let window = page::slice(all, &want(ctx, args, None, None), requests);
    render(
        ctx,
        res,
        &window,
        requested,
        all_fields,
        None,
        Labels::plain("webhooks"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::FakeApi;
    use crate::output::Mode;
    use serde_json::json;

    fn ctx<'a>(api: &'a FakeApi, argv: &'a [String], mode: Mode) -> Ctx<'a> {
        Ctx {
            api,
            mode,
            argv,
            default_limit: 50,
        }
    }

    fn argv(s: &str) -> Vec<String> {
        s.split(' ').map(String::from).collect()
    }

    #[test]
    fn lists_toon_and_summary() {
        let api = FakeApi::new().route(
            "/contacts/lists",
            Ok(json!({"count": 2, "lists": [
                {"id": 2, "name": "Newsletter", "folderId": 1, "totalSubscribers": 10, "totalBlacklisted": 1, "uniqueSubscribers": 11},
                {"id": 3, "name": "Events", "folderId": 1, "totalSubscribers": 5, "totalBlacklisted": 0, "uniqueSubscribers": 5}
            ]})),
        );
        let a = argv("abrevo lists list");
        let p = lists(&ctx(&api, &a, Mode::Toon), &ListArgs::default()).unwrap();
        assert!(
            p.stdout.starts_with(
                "[2]{id,name,folderId,totalSubscribers,totalBlacklisted,uniqueSubscribers}:"
            ),
            "{}",
            p.stdout
        );
        assert!(p.stdout.ends_with("── shown 2 of 2 lists (complete) · other columns: --fields a,b (list: abrevo schema lists)"), "{}", p.stdout);
    }

    #[test]
    fn unknown_field_fails_before_rendering() {
        let api = FakeApi::new().route("/contacts/lists", Ok(json!({"count": 0, "lists": []})));
        let a = argv("abrevo lists list --fields nmae");
        let args = ListArgs {
            fields: Some("nmae".into()),
            ..Default::default()
        };
        let e = lists(&ctx(&api, &a, Mode::Toon), &args).unwrap_err();
        assert_eq!(e.code, crate::error::exit::USAGE);
        assert!(e.hint.unwrap().contains("did you mean name"));
    }

    #[test]
    fn blocked_reason_filter_is_reported() {
        let api = FakeApi::new().route(
            "/smtp/blockedContacts",
            Ok(json!({"count": 3, "contacts": [
                {"email": "a@example.com", "senderEmail": "news@example.com", "reason": {"code": "hardBounce", "message": "Hard bounce"}, "blockedAt": "2026-01-01T10:00:00.000+01:00"},
                {"email": "b@example.com", "senderEmail": "news@example.com", "reason": {"code": "unsubscribedViaEmail", "message": "Unsubscribed"}, "blockedAt": "2026-01-02T10:00:00.000+01:00"},
                {"email": "c@example.com", "senderEmail": "news@example.com", "reason": {"code": "hardBounce", "message": "Hard bounce"}, "blockedAt": "2026-01-03T10:00:00.000+01:00"}
            ]})),
        );
        let a = argv("abrevo blocked list --reason bounce");
        let p = blocked(
            &ctx(&api, &a, Mode::Toon),
            &ListArgs::default(),
            &BlockedFilters::default(),
            Some("bounce"),
        )
        .unwrap();
        assert!(
            p.stdout
                .starts_with("[2]{email,reason.code,senderEmail,blockedAt}:"),
            "{}",
            p.stdout
        );
        assert!(p.stdout.contains("shown 2 blocked contacts matching reason.code=hardBounce (filtered by abrevo) out of 3 scanned"), "{}", p.stdout);
    }

    #[test]
    fn webhooks_partial_failure_is_an_error() {
        let api = FakeApi::new().route(
            "/webhooks",
            Err(crate::client::ApiError::PermissionDenied {
                path: "/webhooks".into(),
                message: "denied".into(),
            }),
        );
        let a = argv("abrevo webhooks list");
        let e = webhooks(&ctx(&api, &a, Mode::Toon), &ListArgs::default(), None).unwrap_err();
        assert_eq!(e.code, crate::error::exit::AUTH);
        assert!(e.message.contains("nothing was printed"));
    }

    #[test]
    fn json_envelope_has_coverage_and_account() {
        let api = FakeApi::new()
            .route("/senders", Ok(json!({"senders": [{"id": 1, "name": "News", "email": "news@example.com", "active": true}]})))
            .route("/account", Ok(json!({"companyName": "Example Ltd", "email": "owner@example.com"})));
        let a = argv("abrevo senders list --json");
        let p = senders(&ctx(&api, &a, Mode::Json), &ListArgs::default()).unwrap();
        let v: Value = serde_json::from_str(&p.stdout).unwrap();
        assert_eq!(v["meta"]["complete"], json!(true));
        assert_eq!(v["meta"]["total"], json!(1));
        assert_eq!(v["meta"]["account"]["company"], json!("Example Ltd"));
        assert_eq!(v["data"][0]["email"], json!("news@example.com"));
        assert!(p.stderr.starts_with("── shown 1 of 1 senders"));
    }
}
