//! Optional config file: `~/.config/abrevo/config.toml` (or `$ABREVO_CONFIG`).

use crate::error::{Failure, Result};
use serde::Deserialize;
use std::path::PathBuf;

#[derive(Debug, Default, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// Shell command that prints the API key on stdout, run through `sh -c`.
    /// Example: `api_key_cmd = "op read 'op://<vault>/Brevo/api-key'"`.
    pub api_key_cmd: Option<String>,
    #[serde(default)]
    pub defaults: Defaults,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Defaults {
    /// Rows per listing when `--limit` is not given (1..=1000).
    #[serde(default = "default_limit")]
    pub limit: u32,
}

impl Default for Defaults {
    fn default() -> Self {
        Self {
            limit: default_limit(),
        }
    }
}

fn default_limit() -> u32 {
    50
}

pub fn config_path() -> PathBuf {
    if let Some(p) = std::env::var_os("ABREVO_CONFIG") {
        return PathBuf::from(p);
    }
    dirs::home_dir()
        .unwrap_or_default()
        .join(".config/abrevo/config.toml")
}

pub fn load() -> Result<Config> {
    let path = config_path();
    if !path.exists() {
        return Ok(Config::default());
    }
    let text = std::fs::read_to_string(&path)
        .map_err(|e| Failure::local(format!("could not read config {}: {e}", path.display())))?;
    parse(&text).map_err(|f| f.context(format!("config {}", path.display())))
}

pub fn parse(text: &str) -> Result<Config> {
    let cfg: Config = toml::from_str(text).map_err(|e| {
        Failure::usage(format!("invalid config: {}", e.message())).hint(
            "valid keys: api_key_cmd = \"...\" and [defaults] limit = 50 (see config.example.toml)",
        )
    })?;
    if !(1..=crate::output::LISTING_CEILING).contains(&cfg.defaults.limit) {
        return Err(Failure::usage(format!(
            "invalid config: [defaults] limit = {} is outside 1..={}",
            cfg.defaults.limit,
            crate::output::LISTING_CEILING
        )));
    }
    Ok(cfg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_config_has_defaults() {
        let c = parse("").unwrap();
        assert_eq!(c.defaults.limit, 50);
        assert!(c.api_key_cmd.is_none());
    }

    #[test]
    fn unknown_key_is_an_error_not_ignored() {
        let e = parse("api_key = \"x\"").unwrap_err();
        assert_eq!(e.code, crate::error::exit::USAGE);
        assert!(e.hint.unwrap().contains("api_key_cmd"));
    }

    #[test]
    fn limit_out_of_range_is_rejected() {
        assert!(parse("[defaults]\nlimit = 0").is_err());
        assert!(parse("[defaults]\nlimit = 5000").is_err());
        assert_eq!(parse("[defaults]\nlimit = 10").unwrap().defaults.limit, 10);
    }
}
