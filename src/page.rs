//! Offset pagination with a hard ceiling and honest coverage.
//!
//! A window is either complete or says where the next page starts. A failure
//! on any page fails the whole command: no partial listing is ever printed
//! with exit 0.

use crate::client::{Api, Query};
use crate::error::{Failure, Result};
use crate::output::{Coverage, LISTING_CEILING};
use serde_json::Value;

pub struct Source<'a> {
    pub path: String,
    pub query: Query,
    pub items_key: &'a str,
    /// Max rows per request; 0 = the endpoint returns everything at once.
    pub page_max: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Window {
    pub rows: Vec<Value>,
    pub total: Option<u64>,
    pub offset: u64,
    /// Position after the last row read (the next page's offset).
    pub next: u64,
    /// Nothing matches after `next`.
    pub complete: bool,
    /// Rows read (differs from `rows.len()` with a client-side filter).
    pub scanned: u64,
    pub requests: u32,
}

impl Window {
    pub fn coverage(&self, noun: &str, filter: Option<String>) -> Coverage {
        Coverage {
            noun: noun.to_string(),
            shown: self.rows.len() as u64,
            total: self.total,
            offset: self.offset,
            complete: self.complete,
            next_offset: (!self.complete).then_some(self.next),
            scanned: filter.is_some().then_some(self.scanned),
            filter,
        }
    }
}

pub struct Want<'a> {
    pub offset: u64,
    /// Rows to return (after filtering).
    pub limit: u64,
    /// `--all`: refuse up front when more than the ceiling would match.
    pub all: bool,
    pub filter: Option<&'a dyn Fn(&Value) -> bool>,
    /// What to suggest when `--all` would exceed the ceiling.
    pub export: Option<&'a str>,
}

pub fn items(resp: &Value, key: &str) -> Vec<Value> {
    // Brevo answers `{}` instead of `{"contacts": []}` for some empty results.
    resp.get(key)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

pub fn count(resp: &Value) -> Option<u64> {
    resp.get("count").and_then(Value::as_u64)
}

pub fn fetch(api: &dyn Api, src: &Source<'_>, want: &Want<'_>) -> Result<Window> {
    if src.page_max == 0 {
        return fetch_unpaginated(api, src, want);
    }
    let mut rows: Vec<Value> = Vec::new();
    let mut pos = want.offset;
    let mut total = None;
    let mut requests = 0u32;
    let mut scanned = 0u64;
    let complete;
    loop {
        let remaining = want.limit.saturating_sub(rows.len() as u64);
        let page_limit = if want.filter.is_some() {
            u64::from(src.page_max)
        } else {
            remaining.min(u64::from(src.page_max)).max(1)
        };
        let mut q = src.query.clone();
        q.push(("limit".into(), page_limit.to_string()));
        q.push(("offset".into(), pos.to_string()));
        let resp = api.get(&src.path, &q).map_err(|e| {
            Failure::from(e).context(format!(
                "page {} (offset {pos}) failed after {scanned} rows were read; nothing was printed",
                requests + 1
            ))
        })?;
        requests += 1;
        let page = items(&resp, src.items_key);
        total = count(&resp).or(total);
        if requests == 1
            && want.all
            && want.filter.is_none()
            && let Some(t) = total
            && t.saturating_sub(want.offset) > u64::from(LISTING_CEILING)
        {
            let mut f = Failure::usage(format!(
                "{} rows match from offset {}; a listing prints at most {LISTING_CEILING}",
                t.saturating_sub(want.offset),
                want.offset
            ));
            f = match want.export {
                Some(e) => f.hint(format!("dump everything to a file: {e}")),
                None => f.hint("page with --limit and --offset"),
            };
            return Err(f);
        }
        let n = page.len() as u64;
        let mut consumed = 0u64;
        for item in page {
            if rows.len() as u64 >= want.limit {
                break;
            }
            consumed += 1;
            if want.filter.is_none_or(|f| f(&item)) {
                rows.push(item);
            }
        }
        pos += consumed;
        scanned += consumed;
        let page_exhausted = consumed == n;
        let end = (page_exhausted && n < page_limit) || total.is_some_and(|t| pos >= t) || n == 0;
        if end {
            complete = page_exhausted || total.is_some_and(|t| pos >= t);
            break;
        }
        if rows.len() as u64 >= want.limit {
            complete = false;
            break;
        }
    }
    Ok(Window {
        rows,
        total,
        offset: want.offset,
        next: pos,
        complete,
        scanned,
        requests,
    })
}

fn fetch_unpaginated(api: &dyn Api, src: &Source<'_>, want: &Want<'_>) -> Result<Window> {
    let resp = api.get(&src.path, &src.query).map_err(Failure::from)?;
    let all: Vec<Value> = items(&resp, src.items_key)
        .into_iter()
        .filter(|i| want.filter.is_none_or(|f| f(i)))
        .collect();
    Ok(slice(all, want, 1))
}

/// Applies offset/limit to rows already in memory.
pub fn slice(all: Vec<Value>, want: &Want<'_>, requests: u32) -> Window {
    let total = all.len() as u64;
    let start = want.offset.min(total);
    let end = start.saturating_add(want.limit).min(total);
    let rows: Vec<Value> = all
        .into_iter()
        .skip(start as usize)
        .take((end - start) as usize)
        .collect();
    Window {
        rows,
        total: Some(total),
        offset: want.offset,
        next: end,
        complete: end >= total,
        scanned: total,
        requests,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::FakeApi;
    use proptest::prelude::*;
    use serde_json::json;

    fn src(page_max: u32) -> Source<'static> {
        Source {
            path: "/contacts".into(),
            query: vec![],
            items_key: "contacts",
            page_max,
        }
    }

    fn want(offset: u64, limit: u64) -> Want<'static> {
        Want {
            offset,
            limit,
            all: false,
            filter: None,
            export: None,
        }
    }

    #[test]
    fn first_page_incomplete_with_next_offset() {
        let api = FakeApi::with_contacts(120);
        let w = fetch(&api, &src(1000), &want(0, 50)).unwrap();
        assert_eq!(w.rows.len(), 50);
        assert_eq!(w.total, Some(120));
        assert!(!w.complete);
        assert_eq!(w.next, 50);
    }

    #[test]
    fn spans_pages_and_completes() {
        let api = FakeApi::with_contacts(120);
        let w = fetch(&api, &src(50), &want(0, 1000)).unwrap();
        assert_eq!(w.rows.len(), 120);
        assert!(w.complete);
        assert_eq!(w.requests, 3);
    }

    #[test]
    fn all_over_ceiling_refuses_and_points_to_export() {
        let api = FakeApi::with_contacts(1500);
        let w = Want {
            all: true,
            limit: 1000,
            export: Some("abrevo export contacts --out c.jsonl"),
            ..want(0, 1000)
        };
        let e = fetch(&api, &src(1000), &w).unwrap_err();
        assert!(e.message.contains("1500 rows match"));
        assert!(e.hint.unwrap().contains("abrevo export contacts"));
    }

    #[test]
    fn failure_on_a_later_page_fails_everything() {
        let api = FakeApi::with_contacts(300).fail_at_offset(
            200,
            crate::client::ApiError::Server {
                path: "/contacts".into(),
                status: 503,
                attempts: 4,
            },
        );
        let e = fetch(&api, &src(100), &want(0, 1000)).unwrap_err();
        assert!(
            e.message
                .contains("page 3 (offset 200) failed after 200 rows"),
            "{}",
            e.message
        );
        assert!(e.message.contains("nothing was printed"));
    }

    #[test]
    fn filter_scans_and_reports_next_offset_precisely() {
        let api = FakeApi::with_contacts(100); // every 10th is blocklisted
        let f = |v: &Value| v["emailBlacklisted"] == json!(true);
        let w = Want {
            filter: Some(&f),
            ..want(0, 3)
        };
        let r = fetch(&api, &src(1000), &w).unwrap();
        assert_eq!(r.rows.len(), 3);
        assert_eq!(r.next, 30); // ids 10, 20, 30 → stopped right after the 3rd match (position 29)
        assert!(!r.complete);
    }

    #[test]
    fn empty_object_response_is_empty_and_complete() {
        let api = FakeApi::with_contacts(0);
        let w = fetch(&api, &src(1000), &want(0, 50)).unwrap();
        assert!(w.rows.is_empty());
        assert!(w.complete);
    }

    proptest! {
        // Coverage never lies: shown rows are exactly the slice [offset, next)
        // of the dataset, and complete ⇔ next reached the end.
        #[test]
        fn window_matches_dataset(n in 0u64..400, page_max in 1u32..120, offset in 0u64..450, limit in 1u64..300) {
            let api = FakeApi::with_contacts(n);
            let w = fetch(&api, &src(page_max), &want(offset, limit)).unwrap();
            let expect: Vec<u64> = (offset..n).take(limit as usize).map(|i| i + 1).collect();
            let got: Vec<u64> = w.rows.iter().map(|r| r["id"].as_u64().unwrap()).collect();
            prop_assert_eq!(&got, &expect);
            prop_assert_eq!(w.complete, w.next >= n);
            prop_assert_eq!(w.next, offset + got.len() as u64);
        }

        #[test]
        fn slice_matches_dataset(n in 0usize..100, offset in 0u64..120, limit in 1u64..50) {
            let all: Vec<Value> = (0..n).map(|i| json!({"i": i})).collect();
            let w = slice(all, &want(offset, limit), 1);
            let expect = (offset as usize).min(n)..((offset + limit) as usize).min(n);
            prop_assert_eq!(w.rows.len(), expect.len());
            prop_assert_eq!(w.complete, expect.end >= n);
        }
    }
}
