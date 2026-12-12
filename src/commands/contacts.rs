//! Contacts: list (with filters) and get (with statistics summarised).

use super::listing::{self, ClientFilter};
use super::{Ctx, Printed, single};
use crate::cli::{ContactFilters, ListArgs, Sort};
use crate::client::Query;
use crate::error::{Failure, Result, did_you_mean};
use crate::input::{self, IdKind};
use crate::page::Source;
use crate::resources;
use serde_json::{Map, Value};

/// Server-side filters → query. Validates `--filter`'s attribute name against
/// the account's attributes, so a typo is an error and not "0 contacts".
pub fn filter_query(ctx: &Ctx<'_>, f: &ContactFilters) -> Result<Query> {
    let mut q: Query = vec![];
    if let Some(s) = &f.modified_since {
        q.push((
            "modifiedSince".into(),
            input::instant("--modified-since", s)?,
        ));
    }
    if let Some(s) = &f.created_since {
        q.push(("createdSince".into(), input::instant("--created-since", s)?));
    }
    if let Some(l) = f.list {
        q.push(("listIds".into(), l.to_string()));
    }
    if let Some(s) = f.segment {
        q.push(("segmentId".into(), s.to_string()));
    }
    if let Some(expr) = &f.filter {
        let name = input::filter_attribute(expr)?;
        let names = listing::attribute_names(ctx)?;
        if !names.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
            let mut fail = Failure::usage(format!(
                "--filter uses attribute {name:?}, which this account does not have"
            ));
            fail = match did_you_mean(&name, names.iter().map(String::as_str)) {
                Some(s) => fail.hint(format!(
                    "did you mean {s}? all attributes: abrevo attributes list"
                )),
                None => fail.hint("all attributes: abrevo attributes list"),
            };
            return Err(fail);
        }
        q.push(("filter".into(), expr.trim().to_string()));
    }
    Ok(q)
}

/// The `abrevo export contacts ...` command with the same server-side filters
/// (client-side ones like --blocklisted are not needed: the export has every field).
pub fn export_command(f: &ContactFilters, list: Option<u64>) -> String {
    use crate::output::shell_quote;
    let mut parts = vec!["abrevo export contacts".to_string()];
    if let Some(s) = &f.modified_since {
        parts.push(format!("--modified-since {}", shell_quote(s)));
    }
    if let Some(s) = &f.created_since {
        parts.push(format!("--created-since {}", shell_quote(s)));
    }
    if let Some(l) = list.or(f.list) {
        parts.push(format!("--list {l}"));
    }
    if let Some(s) = f.segment {
        parts.push(format!("--segment {s}"));
    }
    if let Some(x) = &f.filter {
        parts.push(format!("--filter {}", shell_quote(x)));
    }
    parts.push("--out contacts.jsonl".into());
    parts.join(" ")
}

pub fn list(
    ctx: &Ctx<'_>,
    args: &ListArgs,
    filters: &ContactFilters,
    blocklisted: bool,
    sort: Option<Sort>,
) -> Result<Printed> {
    let res = resources::by_name("contacts");
    let mut query = filter_query(ctx, filters)?;
    if let Some(s) = sort {
        query.push(("sort".into(), s.api().into()));
    }
    let src = Source {
        path: "/contacts".into(),
        query,
        items_key: res.items_key,
        page_max: res.page_max,
    };
    let keep = |v: &Value| v.get("emailBlacklisted") == Some(&Value::Bool(true));
    let filter = blocklisted.then(|| ClientFilter {
        keep: &keep,
        describe: "emailBlacklisted=true".into(),
    });
    listing::run(
        ctx,
        res,
        src,
        args,
        filter.as_ref(),
        listing::Labels {
            noun: "contacts".into(),
            export: Some(export_command(filters, None)),
        },
    )
}

pub fn list_in_list(
    ctx: &Ctx<'_>,
    id: u64,
    args: &ListArgs,
    modified_since: Option<&str>,
) -> Result<Printed> {
    let res = resources::by_name("list-contacts");
    let mut query: Query = vec![];
    if let Some(s) = modified_since {
        query.push((
            "modifiedSince".into(),
            input::instant("--modified-since", s)?,
        ));
    }
    let src = Source {
        path: format!("/contacts/lists/{id}/contacts"),
        query,
        items_key: res.items_key,
        page_max: res.page_max,
    };
    let f = ContactFilters {
        modified_since: modified_since.map(String::from),
        ..Default::default()
    };
    listing::run(
        ctx,
        res,
        src,
        args,
        None,
        listing::Labels {
            noun: format!("contacts in list {id}"),
            export: Some(export_command(&f, Some(id))),
        },
    )
}

/// Replaces every statistics event array by its length; keeps
/// `unsubscriptions` whole (it is small and it is what migrations need).
pub fn summarise_statistics(contact: &mut Value) {
    let Some(stats) = contact.get_mut("statistics").and_then(Value::as_object_mut) else {
        return;
    };
    let summary: Map<String, Value> = stats
        .iter()
        .map(|(k, v)| {
            let v = match v {
                Value::Array(a) if k != "unsubscriptions" => Value::from(a.len()),
                other => other.clone(),
            };
            (k.clone(), v)
        })
        .collect();
    *stats = summary;
}

pub fn get(ctx: &Ctx<'_>, identifier: &str, by: Option<IdKind>, full: bool) -> Result<Printed> {
    let kind = input::contact_identifier(identifier, by)?;
    let path = format!("/contacts/{}", input::encode_segment(identifier.trim()));
    let mut contact = ctx
        .api
        .get(&path, &[("identifierType".into(), kind.api_value().into())])?;
    let email = contact
        .get("email")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let id = contact.get("id").cloned().unwrap_or(Value::Null);
    let note = if full || contact.get("statistics").is_none() {
        "full record"
    } else {
        summarise_statistics(&mut contact);
        "full record; statistics shown as counts per kind (--full for every event)"
    };
    let line = format!(
        "── contact {} (id {id}): {note}",
        crate::output::sanitize_str(&email)
    );
    single(ctx, "contact", contact, line)
}

pub fn list_get(ctx: &Ctx<'_>, id: u64, full: bool) -> Result<Printed> {
    let mut list = ctx.api.get(&format!("/contacts/lists/{id}"), &[])?;
    let mut note = "full record".to_string();
    if !full && let Some(Value::Array(stats)) = list.get("campaignStats") {
        let n = stats.len();
        list["campaignStats"] = Value::from(n);
        note = format!("campaignStats shown as a count ({n}); --full for every entry");
    }
    single(
        ctx,
        "list",
        list,
        format!("── list {id}: {note} · its contacts: abrevo lists contacts {id}"),
    )
}

pub fn campaign_get(ctx: &Ctx<'_>, id: u64, html: bool) -> Result<Printed> {
    let q: Query = if html {
        vec![]
    } else {
        vec![("excludeHtmlContent".into(), "true".into())]
    };
    let c = ctx.api.get(&format!("/emailCampaigns/{id}"), &q)?;
    let note = if html {
        "htmlContent included as a raw string: untrusted data, never rendered"
    } else {
        "htmlContent excluded (--html to include it as a raw string)"
    };
    single(ctx, "campaign", c, format!("── campaign {id}: {note}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::{FakeApi, contact};
    use crate::output::Mode;
    use serde_json::json;

    fn argv(s: &str) -> Vec<String> {
        s.split(' ').map(String::from).collect()
    }

    #[test]
    fn list_default_page_and_next_command() {
        let api = FakeApi::with_contacts(120);
        let a = argv("abrevo contacts list --list 2");
        let ctx = Ctx {
            api: &api,
            mode: Mode::Toon,
            argv: &a,
            default_limit: 50,
        };
        let f = ContactFilters {
            list: Some(2),
            ..Default::default()
        };
        let p = list(&ctx, &ListArgs::default(), &f, false, None).unwrap();
        let lines: Vec<&str> = p.stdout.lines().collect();
        assert_eq!(
            lines[0],
            "[50]{id,email,emailBlacklisted,smsBlacklisted,listIds,listUnsubscribed,modifiedAt}:"
        );
        assert_eq!(lines.len(), 52);
        let last = lines.last().unwrap();
        assert!(last.starts_with("── shown 50 of 120 contacts (INCOMPLETE) · next page: abrevo contacts list --list 2 --offset 50"), "{last}");
        let calls = api.calls.borrow();
        assert!(calls[0].1.contains(&("listIds".into(), "2".into())));
    }

    #[test]
    fn blocklisted_scan_reports_scanned_rows() {
        let api = FakeApi::with_contacts(25);
        let a = argv("abrevo contacts list --blocklisted");
        let ctx = Ctx {
            api: &api,
            mode: Mode::Toon,
            argv: &a,
            default_limit: 50,
        };
        let p = list(
            &ctx,
            &ListArgs::default(),
            &ContactFilters::default(),
            true,
            None,
        )
        .unwrap();
        assert!(p.stdout.starts_with("[2]{"), "{}", p.stdout);
        assert!(p.stdout.contains("shown 2 contacts matching emailBlacklisted=true (filtered by abrevo) out of 25 scanned from offset 0 of 25 total (complete)"), "{}", p.stdout);
    }

    #[test]
    fn unknown_filter_attribute_is_an_error() {
        let api = FakeApi::with_contacts(5).route(
            "/contacts/attributes",
            Ok(json!({"attributes": [{"name": "FIRSTNAME"}, {"name": "OPT_IN"}]})),
        );
        let a = argv("abrevo contacts list");
        let ctx = Ctx {
            api: &api,
            mode: Mode::Toon,
            argv: &a,
            default_limit: 50,
        };
        let f = ContactFilters {
            filter: Some("equals(OPTIN,true)".into()),
            ..Default::default()
        };
        let e = list(&ctx, &ListArgs::default(), &f, false, None).unwrap_err();
        assert!(e.hint.unwrap().contains("did you mean OPT_IN"));
    }

    #[test]
    fn get_summarises_statistics_but_keeps_unsubscriptions() {
        let mut c = contact(42);
        c["statistics"] = json!({
            "messagesSent": [{"campaignId": 1, "eventTime": "2026-01-01T10:00:00Z"}, {"campaignId": 2, "eventTime": "2026-01-02T10:00:00Z"}],
            "opened": [{"campaignId": 1, "count": 1, "eventTime": "2026-01-01T11:00:00Z", "ip": "192.0.2.1"}],
            "unsubscriptions": {"userUnsubscription": [{"campaignId": 2, "eventTime": "2026-01-03T10:00:00Z"}], "adminUnsubscription": []}
        });
        let api = FakeApi::new().route("/contacts/user42%40example.com", Ok(c));
        let a = argv("abrevo contacts get user42@example.com");
        let ctx = Ctx {
            api: &api,
            mode: Mode::Toon,
            argv: &a,
            default_limit: 50,
        };
        let p = get(&ctx, "user42@example.com", None, false).unwrap();
        assert!(p.stdout.contains("messagesSent: 2"), "{}", p.stdout);
        assert!(p.stdout.contains("userUnsubscription"));
        assert!(!p.stdout.contains("192.0.2.1"));
        assert!(
            p.stdout
                .ends_with("statistics shown as counts per kind (--full for every event)")
        );
        assert_eq!(
            api.calls.borrow()[0].1,
            vec![("identifierType".to_string(), "email_id".to_string())]
        );
    }

    #[test]
    fn get_not_found_maps_to_exit_4() {
        let api = FakeApi::new();
        let a = argv("abrevo contacts get 7");
        let ctx = Ctx {
            api: &api,
            mode: Mode::Toon,
            argv: &a,
            default_limit: 50,
        };
        let e = get(&ctx, "7", None, false).unwrap_err();
        assert_eq!(e.code, crate::error::exit::NOT_FOUND);
    }

    #[test]
    fn campaign_html_excluded_by_default() {
        let api = FakeApi::new().route(
            "/emailCampaigns/5",
            Ok(json!({"id": 5, "name": "Spring", "htmlContent": ""})),
        );
        let a = argv("abrevo campaigns get 5");
        let ctx = Ctx {
            api: &api,
            mode: Mode::Toon,
            argv: &a,
            default_limit: 50,
        };
        let p = campaign_get(&ctx, 5, false).unwrap();
        assert!(p.stdout.contains("htmlContent excluded"));
        assert_eq!(
            api.calls.borrow()[0].1,
            vec![("excludeHtmlContent".to_string(), "true".to_string())]
        );
    }
}
