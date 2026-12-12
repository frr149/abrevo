//! abrevo: a read-only Brevo CLI for agents.
//!
//! Everything lives in the library so tests compile once; `main.rs` only calls
//! [`run`]. See `docs/PRD.md` for the contract.

pub mod auth;
pub mod cli;
pub mod client;
pub mod commands;
pub mod config;
pub mod error;
#[cfg(test)]
pub mod fake;
pub mod input;
pub mod output;
pub mod page;
pub mod resources;

use clap::Parser;
use cli::{
    BlockedCmd, CampaignsCmd, Cli, Command, ContactsCmd, ExportCmd, ListsCmd, SimpleCmd,
    WebhooksCmd,
};
use commands::{Ctx, Printed, account, contacts, export, listing, raw, schema};
use error::Failure;
use output::Mode;

/// Runs the CLI and returns the process exit code.
pub fn run() -> i32 {
    let argv: Vec<String> = std::env::args().collect();
    let cli = match Cli::try_parse_from(&argv) {
        Ok(c) => c,
        Err(e) => {
            let _ = e.print();
            return e.exit_code();
        }
    };
    let mode = if cli.pretty {
        Mode::Pretty
    } else if cli.json {
        Mode::Json
    } else {
        Mode::Toon
    };
    match dispatch(&cli, mode, &argv) {
        Ok(p) => {
            if !p.stdout.is_empty() {
                println!("{}", auth::redact(&p.stdout));
            }
            if !p.stderr.is_empty() {
                eprintln!("{}", auth::redact(&p.stderr));
            }
            p.code
        }
        Err(f) => {
            eprintln!("{}", auth::redact(&f.render()));
            f.code
        }
    }
}

fn config_desc() -> String {
    let path = config::config_path();
    let shown = match dirs::home_dir() {
        Some(h) => path
            .strip_prefix(&h)
            .map(|p| format!("~/{}", p.display()))
            .unwrap_or_else(|_| path.display().to_string()),
        None => path.display().to_string(),
    };
    if path.exists() {
        format!("config file {shown} loaded")
    } else {
        format!("no config file at {shown} (optional)")
    }
}

fn dispatch(cli: &Cli, mode: Mode, argv: &[String]) -> Result<Printed, Failure> {
    if let Command::Schema(a) = &cli.command {
        return schema::run(mode, a.resource.as_deref());
    }
    let config = config::load()?;
    let base = client::base_url_from_env(std::env::var("ABREVO_BASE_URL").ok())?;
    let key = auth::resolve(
        cli.api_key.as_deref(),
        std::env::var("BREVO_API_KEY").ok(),
        &config,
        &auth::sh_runner,
    );

    if let Command::Doctor = cli.command {
        let api = match &key {
            Ok((k, _)) => Some(client::HttpApi::new(base, k.clone())?),
            Err(_) => None,
        };
        let input = account::DoctorInput {
            config_desc: config_desc(),
            key,
        };
        return Ok(account::doctor(
            api.as_ref().map(|a| a as &dyn client::Api),
            mode,
            input,
        ));
    }

    let (key, source) = key?;
    let api = client::HttpApi::new(base, key)?;
    let ctx = Ctx {
        api: &api,
        mode,
        argv,
        default_limit: config.defaults.limit,
    };
    match &cli.command {
        Command::Doctor | Command::Schema(_) => unreachable!("handled above"),
        Command::Whoami => account::whoami(&ctx, source),
        Command::Account => account::account(&ctx),
        Command::Contacts(ContactsCmd::List {
            list,
            filters,
            blocklisted,
            sort,
        }) => contacts::list(&ctx, list, filters, *blocklisted, *sort),
        Command::Contacts(ContactsCmd::Get {
            identifier,
            by,
            full,
        }) => contacts::get(&ctx, identifier, *by, *full),
        Command::Lists(ListsCmd::List(a)) => listing::lists(&ctx, a),
        Command::Lists(ListsCmd::Get { id, full }) => contacts::list_get(&ctx, *id, *full),
        Command::Lists(ListsCmd::Contacts {
            id,
            list,
            modified_since,
        }) => contacts::list_in_list(&ctx, *id, list, modified_since.as_deref()),
        Command::Folders(SimpleCmd::List(a)) => listing::folders(&ctx, a),
        Command::Attributes(SimpleCmd::List(a)) => listing::attributes(&ctx, a),
        Command::Segments(SimpleCmd::List(a)) => listing::segments(&ctx, a),
        Command::Senders(SimpleCmd::List(a)) => listing::senders(&ctx, a),
        Command::Blocked(BlockedCmd::List {
            list,
            filters,
            reason,
        }) => listing::blocked(&ctx, list, filters, reason.as_deref()),
        Command::Campaigns(CampaignsCmd::List { list, status, kind }) => {
            listing::campaigns(&ctx, list, *status, *kind)
        }
        Command::Campaigns(CampaignsCmd::Get { id, html }) => {
            contacts::campaign_get(&ctx, *id, *html)
        }
        Command::Webhooks(WebhooksCmd::List { list, kind }) => listing::webhooks(&ctx, list, *kind),
        Command::Export(ExportCmd::Contacts { target, filters }) => {
            let res = resources::by_name("contacts");
            let plan = export::Plan {
                resource: "contacts",
                noun: "contacts",
                path: "/contacts".into(),
                query: contacts::filter_query(&ctx, filters)?,
                items_key: res.items_key,
                page_max: res.page_max,
            };
            export::run(&ctx, &plan, target, &mut |s| {
                eprintln!("{}", auth::redact(s))
            })
        }
        Command::Export(ExportCmd::Blocked { target, filters }) => {
            let res = resources::by_name("blocked");
            let plan = export::Plan {
                resource: "blocked",
                noun: "blocked contacts",
                path: "/smtp/blockedContacts".into(),
                query: listing::blocked_query(filters, chrono::Utc::now().date_naive())?,
                items_key: res.items_key,
                page_max: res.page_max,
            };
            export::run(&ctx, &plan, target, &mut |s| {
                eprintln!("{}", auth::redact(s))
            })
        }
        Command::Raw(r) => raw::run(&ctx, &r.method, &r.path, &r.query, r.max_bytes),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn exit_codes_are_distinct() {
        use super::error::exit::*;
        let mut v = vec![OK, ERROR, USAGE, AUTH, NOT_FOUND, RATE_LIMITED, NETWORK];
        v.sort_unstable();
        v.dedup();
        assert_eq!(v.len(), 7);
    }
}
