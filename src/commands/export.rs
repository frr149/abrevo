//! `abrevo export`: full dumps to JSONL, resumable, verified.
//!
//! Contract: one JSON object per line, exactly as Brevo returned it, oldest
//! first (`sort=asc`, so records created during the export land at the end).
//! A sidecar `<file>.meta.json` records the account, filters and progress.
//! The command exits 0 only if the file holds as many records as Brevo
//! reports at the end; otherwise it says what is missing and how to recover.

use super::account::identity_line;
use super::{Ctx, Printed};
use crate::cli::ExportTarget;
use crate::client::Query;
use crate::error::{Failure, Result, exit};
use crate::output;
use crate::page;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};

pub struct Plan {
    /// "contacts" or "blocked".
    pub resource: &'static str,
    pub noun: &'static str,
    pub path: String,
    pub query: Query,
    pub items_key: &'static str,
    pub page_max: u32,
}

pub fn meta_path(out: &Path) -> PathBuf {
    let mut s = out.as_os_str().to_owned();
    s.push(".meta.json");
    PathBuf::from(s)
}

fn filters_value(q: &Query) -> Value {
    Value::Object(q.iter().map(|(k, v)| (k.clone(), json!(v))).collect())
}

/// Counts complete records and cuts a trailing partial line (from a crash
/// mid-write) so a resume never leaves a broken line in the middle.
pub fn complete_records(path: &Path) -> Result<u64> {
    let io = |e: std::io::Error| Failure::local(format!("could not read {}: {e}", path.display()));
    let f = fs::File::open(path).map_err(io)?;
    let mut reader = BufReader::new(f);
    let mut good_bytes = 0u64;
    let mut records = 0u64;
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader.read_line(&mut line).map_err(io)?;
        if n == 0 {
            break;
        }
        let whole = line.ends_with('\n') && serde_json::from_str::<Value>(line.trim_end()).is_ok();
        if !whole {
            break;
        }
        good_bytes += n as u64;
        records += 1;
    }
    let len = fs::metadata(path).map_err(io)?.len();
    if good_bytes < len {
        OpenOptions::new()
            .write(true)
            .open(path)
            .and_then(|f| f.set_len(good_bytes))
            .map_err(io)?;
    }
    Ok(records)
}

pub fn sha256_file(path: &Path) -> Result<String> {
    let mut f = fs::File::open(path)
        .map_err(|e| Failure::local(format!("could not read {}: {e}", path.display())))?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f
            .read(&mut buf)
            .map_err(|e| Failure::local(e.to_string()))?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn write_meta(path: &Path, meta: &Value) -> Result<()> {
    fs::write(
        path,
        serde_json::to_string_pretty(meta).unwrap_or_default() + "\n",
    )
    .map_err(|e| Failure::local(format!("could not write {}: {e}", path.display())))
}

pub fn run(
    ctx: &Ctx<'_>,
    plan: &Plan,
    target: &ExportTarget,
    progress: &mut dyn FnMut(&str),
) -> Result<Printed> {
    let out = &target.out;
    let meta_file = meta_path(out);
    let file_desc = out.display().to_string();
    let filters = filters_value(&plan.query);

    // Decide where to start before any API call that could be wasted.
    let exists = out.exists();
    if exists && !target.resume && !target.force {
        return Err(
            Failure::usage(format!("{file_desc} already exists; nothing was written"))
                .hint("add --resume to continue that export, or --force to start over"),
        );
    }
    let mut started_at = chrono::Utc::now().to_rfc3339();
    let mut start = 0u64;
    if target.resume && exists {
        let prev: Value = fs::read_to_string(&meta_file)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .ok_or_else(|| {
                Failure::usage(format!(
                    "cannot resume: {} is missing or unreadable",
                    meta_file.display()
                ))
                .hint("start over with --force")
            })?;
        if prev["resource"] != json!(plan.resource) || prev["filters"] != filters {
            return Err(Failure::usage(format!(
                "cannot resume: {file_desc} was exported with different options (resource {}, filters {})",
                prev["resource"], prev["filters"]
            ))
            .hint("run with the same filters, or start over with --force"));
        }
        if let Some(s) = prev["started_at"].as_str() {
            started_at = s.to_string();
        }
        start = complete_records(out)?;
    }

    let (identity, id_line) = identity_line(ctx.api)?;
    progress(&format!(
        "info: exporting {} from Brevo account {id_line} to {file_desc}, starting at offset {start}",
        plan.noun
    ));

    let mut file = OpenOptions::new()
        .create(true)
        .append(start > 0)
        .write(true)
        .truncate(start == 0)
        .open(out)
        .map_err(|e| Failure::local(format!("could not open {file_desc}: {e}")))?;

    let mut meta = json!({
        "tool": concat!("abrevo ", env!("CARGO_PKG_VERSION")),
        "resource": plan.resource,
        "endpoint": format!("GET {}", plan.path),
        "filters": filters,
        "order": "sort=asc (oldest first)",
        "account": identity,
        "started_at": started_at,
        "status": "in_progress",
        "records": start,
        "resumed_from": start,
    });
    write_meta(&meta_file, &meta)?;

    let mut pos = start;
    let mut requests = 0u32;
    let mut api_total: Option<u64> = None;
    loop {
        let mut q = plan.query.clone();
        q.push(("sort".into(), "asc".into()));
        q.push(("limit".into(), plan.page_max.to_string()));
        q.push(("offset".into(), pos.to_string()));
        let resp = match ctx.api.get(&plan.path, &q) {
            Ok(r) => r,
            Err(e) => {
                let f = Failure::from(e);
                meta["status"] = json!("failed");
                meta["error"] = json!(f.message);
                meta["records"] = json!(pos);
                write_meta(&meta_file, &meta)?;
                return Err(Failure {
                    message: format!(
                        "{}; export stopped at offset {pos}: {file_desc} holds {pos} complete records",
                        f.message
                    ),
                    hint: Some(format!(
                        "{}; then run the same command with --resume to continue from record {pos}",
                        f.hint.unwrap_or_default()
                    )),
                    code: f.code,
                });
            }
        };
        requests += 1;
        api_total = page::count(&resp).or(api_total);
        let items = page::items(&resp, plan.items_key);
        let n = items.len() as u64;
        let mut buf = String::new();
        for item in &items {
            buf.push_str(&serde_json::to_string(item).unwrap_or_default());
            buf.push('\n');
        }
        file.write_all(buf.as_bytes())
            .and_then(|_| file.flush())
            .map_err(|e| {
                Failure::local(format!(
                    "could not write {file_desc}: {e}; it holds {pos} complete records"
                ))
                .hint("free disk space, then rerun with --resume")
            })?;
        pos += n;
        meta["records"] = json!(pos);
        write_meta(&meta_file, &meta)?;
        if let Some(t) = api_total {
            progress(&format!("info: {pos} of {t} {} written", plan.noun));
        }
        if n < u64::from(plan.page_max) || api_total.is_some_and(|t| pos >= t) {
            break;
        }
    }
    drop(file);

    let records = complete_records(out)?;
    let sha = sha256_file(out)?;
    let complete = api_total.is_none_or(|t| t == records);
    meta["status"] = json!(if complete {
        "complete"
    } else {
        "count_mismatch"
    });
    meta["records"] = json!(records);
    meta["api_total"] = json!(api_total);
    meta["sha256"] = json!(sha);
    meta["finished_at"] = json!(chrono::Utc::now().to_rfc3339());
    write_meta(&meta_file, &meta)?;

    if !complete {
        let t = api_total.unwrap_or(0);
        return Err(Failure::new(exit::ERROR, format!(
            "{file_desc} holds {records} records but Brevo reports {t}; the data changed during the export (offset paging can skip or repeat records when that happens)"
        ))
        .hint("run the same command with --force to export again from the start"));
    }

    let summary = json!({
        "export": plan.resource,
        "file": file_desc,
        "meta_file": meta_file.display().to_string(),
        "records": records,
        "api_total": api_total,
        "sha256": sha,
        "account": id_line,
        "resumed_from": start,
        "requests": requests,
    });
    let line = format!(
        "── exported {records} of {} {} to {file_desc} (complete) · sha256 {sha}",
        api_total.map_or("?".to_string(), |t| t.to_string()),
        plan.noun
    );
    if ctx.mode.is_json() {
        return Ok(Printed {
            stdout: output::json(&summary, ctx.mode),
            stderr: line,
            code: 0,
        });
    }
    Ok(Printed::ok(format!("{}\n{line}", output::toon(&summary)?)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::ApiError;
    use crate::fake::FakeApi;
    use crate::output::Mode;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("abrevo-test-{}-{name}", std::process::id()));
        let _ = fs::remove_file(&d);
        let _ = fs::remove_file(meta_path(&d));
        d
    }

    fn plan() -> Plan {
        Plan {
            resource: "contacts",
            noun: "contacts",
            path: "/contacts".into(),
            query: vec![],
            items_key: "contacts",
            page_max: 100,
        }
    }

    fn target(out: &Path, resume: bool, force: bool) -> ExportTarget {
        ExportTarget {
            out: out.to_path_buf(),
            resume,
            force,
        }
    }

    fn with_account(api: FakeApi) -> FakeApi {
        api.route(
            "/account",
            Ok(json!({"companyName": "Example Ltd", "email": "owner@example.com"})),
        )
    }

    #[test]
    fn exports_everything_with_hash() {
        let out = tmp("all");
        let api = with_account(FakeApi::with_contacts(250));
        let a = vec!["abrevo".to_string()];
        let ctx = Ctx {
            api: &api,
            mode: Mode::Toon,
            argv: &a,
            default_limit: 50,
        };
        let mut log = vec![];
        let p = run(&ctx, &plan(), &target(&out, false, false), &mut |s| {
            log.push(s.to_string())
        })
        .unwrap();
        assert_eq!(fs::read_to_string(&out).unwrap().lines().count(), 250);
        assert!(p.stdout.contains("records: 250"), "{}", p.stdout);
        assert!(p.stdout.contains(&sha256_file(&out).unwrap()));
        assert!(log[0].contains("Example Ltd (login owner@example.com)"));
        let meta: Value =
            serde_json::from_str(&fs::read_to_string(meta_path(&out)).unwrap()).unwrap();
        assert_eq!(meta["status"], json!("complete"));
        assert!(
            api.calls
                .borrow()
                .iter()
                .any(|(_, q)| q.contains(&("sort".into(), "asc".into())))
        );
    }

    #[test]
    fn refuses_to_overwrite() {
        let out = tmp("exists");
        fs::write(&out, "x\n").unwrap();
        let api = with_account(FakeApi::with_contacts(1));
        let a = vec!["abrevo".to_string()];
        let ctx = Ctx {
            api: &api,
            mode: Mode::Toon,
            argv: &a,
            default_limit: 50,
        };
        let e = run(&ctx, &plan(), &target(&out, false, false), &mut |_| {}).unwrap_err();
        assert!(e.message.contains("nothing was written"));
        assert!(api.calls.borrow().is_empty());
    }

    #[test]
    fn failure_then_resume_completes_without_duplicates() {
        let out = tmp("resume");
        let a = vec!["abrevo".to_string()];
        let failing = with_account(FakeApi::with_contacts(250).fail_at_offset(
            200,
            ApiError::RateLimited {
                path: "/contacts".into(),
                attempts: 6,
            },
        ));
        let ctx = Ctx {
            api: &failing,
            mode: Mode::Toon,
            argv: &a,
            default_limit: 50,
        };
        let e = run(&ctx, &plan(), &target(&out, false, false), &mut |_| {}).unwrap_err();
        assert_eq!(e.code, exit::RATE_LIMITED);
        assert!(
            e.message.contains("holds 200 complete records"),
            "{}",
            e.message
        );
        assert!(e.hint.unwrap().contains("--resume"));
        // Simulate a crash mid-line on top of it.
        let mut f = OpenOptions::new().append(true).open(&out).unwrap();
        f.write_all(b"{\"id\": 20").unwrap();
        drop(f);
        let ok = with_account(FakeApi::with_contacts(250));
        let ctx = Ctx {
            api: &ok,
            mode: Mode::Toon,
            argv: &a,
            default_limit: 50,
        };
        let p = run(&ctx, &plan(), &target(&out, true, false), &mut |_| {}).unwrap();
        let ids: Vec<u64> = fs::read_to_string(&out)
            .unwrap()
            .lines()
            .map(|l| {
                serde_json::from_str::<Value>(l).unwrap()["id"]
                    .as_u64()
                    .unwrap()
            })
            .collect();
        assert_eq!(ids, (1..=250).collect::<Vec<_>>());
        assert!(p.stdout.contains("resumed_from: 200"));
    }

    #[test]
    fn resume_with_other_filters_is_refused() {
        let out = tmp("filters");
        let a = vec!["abrevo".to_string()];
        let api = with_account(FakeApi::with_contacts(10));
        let ctx = Ctx {
            api: &api,
            mode: Mode::Toon,
            argv: &a,
            default_limit: 50,
        };
        run(&ctx, &plan(), &target(&out, false, false), &mut |_| {}).unwrap();
        let mut p2 = plan();
        p2.query.push(("listIds".into(), "3".into()));
        let e = run(&ctx, &p2, &target(&out, true, false), &mut |_| {}).unwrap_err();
        assert!(e.message.contains("different options"));
    }

    #[test]
    fn count_mismatch_is_not_success() {
        let out = tmp("mismatch");
        let a = vec!["abrevo".to_string()];
        let api = with_account(FakeApi::new().route(
            "/contacts",
            Ok(json!({"count": 5, "contacts": [{"id": 1}, {"id": 2}]})),
        ));
        let ctx = Ctx {
            api: &api,
            mode: Mode::Toon,
            argv: &a,
            default_limit: 50,
        };
        let e = run(&ctx, &plan(), &target(&out, false, false), &mut |_| {}).unwrap_err();
        assert!(
            e.message.contains("holds 2 records but Brevo reports 5"),
            "{}",
            e.message
        );
    }
}
