//! `abrevo schema`: what exists, machine-readable (resources, columns, fields,
//! exit codes), so an agent does not have to guess names.

use super::Printed;
use crate::error::{Failure, Result, did_you_mean, exit};
use crate::output::{self, Mode};
use crate::resources::{self, RESOURCES};
use serde_json::{Value, json};

pub fn run(mode: Mode, resource: Option<&str>) -> Result<Printed> {
    let data = match resource {
        None => {
            let res: Vec<Value> = RESOURCES
                .iter()
                .map(|r| {
                    json!({
                        "name": r.name,
                        "command": r.command,
                        "endpoint": r.endpoint,
                        "page_max": r.page_max,
                        "default_columns": r.default_columns.join(";"),
                        "export": r.export.unwrap_or(""),
                    })
                })
                .collect();
            json!({
                "resources": res,
                "exit_codes": [
                    {"code": exit::OK, "meaning": "ok"},
                    {"code": exit::ERROR, "meaning": "API or local error (bad request, I/O, incomplete export)"},
                    {"code": exit::USAGE, "meaning": "usage: bad flag value, unknown field, conflicting options"},
                    {"code": exit::AUTH, "meaning": "key rejected, IP not authorised, or permission denied"},
                    {"code": exit::NOT_FOUND, "meaning": "not found"},
                    {"code": exit::RATE_LIMITED, "meaning": "still rate limited after retries"},
                    {"code": exit::NETWORK, "meaning": "network error"},
                ],
                "read_only": true,
            })
        }
        Some(name) => {
            let Some(r) = resources::find(name) else {
                let mut f = Failure::usage(format!("unknown resource {name:?}"));
                let names: Vec<&str> = RESOURCES.iter().map(|r| r.name).collect();
                f = match did_you_mean(name, names.iter().copied()) {
                    Some(s) => f.hint(format!("did you mean {s}? all: {}", names.join(", "))),
                    None => f.hint(format!("all: {}", names.join(", "))),
                };
                return Err(f);
            };
            let fields: Vec<Value> = r
                .fields
                .iter()
                .map(|f| json!({"field": f, "default": r.default_columns.contains(f)}))
                .collect();
            let mut v = json!({"resource": r.name, "command": r.command, "fields": fields});
            if let Some(p) = r.dynamic_prefix {
                v["dynamic"] = json!(format!(
                    "{p}<NAME> for any name in `abrevo attributes list`"
                ));
            }
            v
        }
    };
    if mode.is_json() {
        return Ok(Printed::ok(output::json(&data, mode)));
    }
    Ok(Printed::ok(output::toon(&data)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overview_lists_every_resource_and_exit_code() {
        let p = run(Mode::Toon, None).unwrap();
        assert!(
            p.stdout
                .contains(&format!("resources[{}]", RESOURCES.len())),
            "{}",
            p.stdout
        );
        assert!(p.stdout.contains("exit_codes[7]"));
    }

    #[test]
    fn resource_fields() {
        let p = run(Mode::Toon, Some("blocked")).unwrap();
        assert!(p.stdout.contains("reason.code,true"), "{}", p.stdout);
        let e = run(Mode::Toon, Some("contact")).unwrap_err();
        assert!(e.hint.unwrap().contains("did you mean contacts"));
    }
}
