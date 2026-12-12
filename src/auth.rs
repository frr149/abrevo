//! API key resolution and redaction.
//!
//! Order: `--api-key` → `BREVO_API_KEY` → `api_key_cmd` (config). abrevo never
//! writes the key anywhere; every message that leaves the process goes through
//! [`redact`].

use crate::config::Config;
use crate::error::{Failure, Result, exit};
use std::sync::OnceLock;

static KNOWN_KEY: OnceLock<String> = OnceLock::new();

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeySource {
    Flag,
    Env,
    Command,
}

impl KeySource {
    pub fn describe(self) -> &'static str {
        match self {
            KeySource::Flag => "--api-key flag",
            KeySource::Env => "BREVO_API_KEY env var",
            KeySource::Command => "api_key_cmd in config",
        }
    }
}

/// Runs a shell command and returns its stdout (injectable for tests).
pub type Runner<'a> = &'a dyn Fn(&str) -> std::io::Result<std::process::Output>;

pub fn sh_runner(cmd: &str) -> std::io::Result<std::process::Output> {
    std::process::Command::new("sh").arg("-c").arg(cmd).output()
}

pub fn resolve(
    flag: Option<&str>,
    env: Option<String>,
    config: &Config,
    runner: Runner<'_>,
) -> Result<(String, KeySource)> {
    let (key, source) = if let Some(k) = flag.map(str::trim).filter(|k| !k.is_empty()) {
        (k.to_string(), KeySource::Flag)
    } else if let Some(k) = env.as_deref().map(str::trim).filter(|k| !k.is_empty()) {
        (k.to_string(), KeySource::Env)
    } else if let Some(cmd) = &config.api_key_cmd {
        (run_cmd(cmd, runner)?, KeySource::Command)
    } else {
        return Err(Failure::new(exit::AUTH, "no Brevo API key configured").hint(
            "export BREVO_API_KEY=xkeysib-..., or set api_key_cmd = \"op read 'op://<vault>/<item>/<field>'\" in ~/.config/abrevo/config.toml",
        ));
    };
    remember(&key);
    Ok((key, source))
}

fn run_cmd(cmd: &str, runner: Runner<'_>) -> Result<String> {
    let out = runner(cmd).map_err(|e| {
        Failure::new(exit::AUTH, format!("could not run api_key_cmd: {e}"))
            .hint("check that the command exists and runs in `sh -c`")
    })?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(Failure::new(
            exit::AUTH,
            format!("api_key_cmd failed: {}", redact(stderr.trim())),
        )
        .hint(format!("run it by hand to see why: sh -c {cmd:?}")));
    }
    let key = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if key.is_empty() {
        return Err(Failure::new(exit::AUTH, "api_key_cmd printed nothing")
            .hint("the command must print the key on stdout"));
    }
    Ok(key)
}

/// Registers a secret so [`redact`] removes it from any later message.
pub fn remember(key: &str) {
    let _ = KNOWN_KEY.set(key.to_string());
}

/// Removes API keys from a message: the resolved key (whatever its shape) and
/// anything that looks like a Brevo key (`xkeysib-...`, `xsmtpsib-...`).
pub fn redact(text: &str) -> String {
    let mut out = text.to_string();
    if let Some(k) = KNOWN_KEY.get()
        && !k.is_empty()
    {
        out = out.replace(k.as_str(), "[redacted]");
    }
    redact_patterns(&out)
}

fn redact_patterns(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    loop {
        let next = ["xkeysib-", "xsmtpsib-"]
            .iter()
            .filter_map(|p| rest.find(p))
            .min();
        let Some(pos) = next else {
            out.push_str(rest);
            return out;
        };
        out.push_str(&rest[..pos]);
        let tail = &rest[pos..];
        let prefix_len = tail.find('-').map_or(0, |i| i + 1);
        let end = tail[prefix_len..]
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
            .map_or(tail.len(), |i| i + prefix_len);
        if end == prefix_len {
            // Just the prefix (documentation text such as "xkeysib-..."): keep it.
            out.push_str(&tail[..prefix_len]);
        } else {
            out.push_str("[redacted]");
        }
        rest = &tail[end..];
    }
}

/// What kind of key it looks like, for `doctor`.
pub fn key_shape(key: &str) -> &'static str {
    if key.starts_with("xkeysib-") {
        "REST API key (xkeysib-)"
    } else if key.starts_with("xsmtpsib-") {
        "SMTP key (xsmtpsib-): does not work with the REST API"
    } else {
        "unrecognised format (Brevo REST keys start with xkeysib-)"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::os::unix::process::ExitStatusExt;

    fn out(code: i32, stdout: &str, stderr: &str) -> std::process::Output {
        std::process::Output {
            status: std::process::ExitStatus::from_raw(code << 8),
            stdout: stdout.as_bytes().to_vec(),
            stderr: stderr.as_bytes().to_vec(),
        }
    }

    fn never(_: &str) -> std::io::Result<std::process::Output> {
        panic!("runner must not be called")
    }

    #[test]
    fn flag_beats_env_beats_command() {
        let cfg = Config {
            api_key_cmd: Some("x".into()),
            ..Default::default()
        };
        let (k, s) = resolve(
            Some("xkeysib-flag"),
            Some("xkeysib-env".into()),
            &cfg,
            &never,
        )
        .unwrap();
        assert_eq!((k.as_str(), s), ("xkeysib-flag", KeySource::Flag));
        let (k, s) = resolve(None, Some(" xkeysib-env ".into()), &cfg, &never).unwrap();
        assert_eq!((k.as_str(), s), ("xkeysib-env", KeySource::Env));
        let r = |_: &str| Ok(out(0, "xkeysib-cmd\n", ""));
        let (k, s) = resolve(None, Some("  ".into()), &cfg, &r).unwrap();
        assert_eq!((k.as_str(), s), ("xkeysib-cmd", KeySource::Command));
    }

    #[test]
    fn missing_key_says_how_to_configure() {
        let e = resolve(None, None, &Config::default(), &never).unwrap_err();
        assert_eq!(e.code, exit::AUTH);
        assert!(e.hint.unwrap().contains("BREVO_API_KEY"));
    }

    #[test]
    fn failing_command_is_reported_with_redacted_stderr() {
        let cfg = Config {
            api_key_cmd: Some("op read x".into()),
            ..Default::default()
        };
        let r = |_: &str| Ok(out(1, "", "bad xkeysib-abc123 here"));
        let e = resolve(None, None, &cfg, &r).unwrap_err();
        assert!(!e.message.contains("abc123"), "{}", e.message);
        let r = |_: &str| Ok(out(0, "  \n", ""));
        assert!(
            resolve(None, None, &cfg, &r)
                .unwrap_err()
                .message
                .contains("printed nothing")
        );
    }

    #[test]
    fn bare_prefix_in_docs_is_kept() {
        assert_eq!(
            redact_patterns("keys start with xkeysib- (REST)"),
            "keys start with xkeysib- (REST)"
        );
        assert_eq!(redact_patterns("(xkeysib-)"), "(xkeysib-)");
        assert_eq!(redact_patterns("k=xkeysib-abc."), "k=[redacted].");
    }

    #[test]
    fn key_shapes() {
        assert!(key_shape("xkeysib-1").starts_with("REST"));
        assert!(key_shape("xsmtpsib-1").contains("does not work"));
        assert!(key_shape("foo").contains("unrecognised"));
    }

    proptest! {
        #[test]
        fn redaction_removes_any_brevo_key(prefix in "[ -~]{0,20}", body in "[A-Za-z0-9-]{1,40}", suffix in "[ ,.;]{0,1}[ -~]{0,20}", smtp in any::<bool>()) {
            let key = if smtp { format!("xsmtpsib-{body}") } else { format!("xkeysib-{body}") };
            let text = format!("{prefix}{key}{suffix}");
            let red = redact_patterns(&text);
            prop_assert!(!red.contains(&key));
        }

        #[test]
        fn redaction_keeps_text_without_keys(text in "[ -~]{0,80}") {
            prop_assume!(!text.contains("xkeysib-") && !text.contains("xsmtpsib-"));
            prop_assert_eq!(redact_patterns(&text), text);
        }
    }
}
