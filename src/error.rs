//! One failure type for the whole CLI: what happened, what to do next, and the
//! exit code. Every error an agent sees goes through here, so the "error then
//! hint" shape and the exit-code table hold everywhere.

use std::fmt;

/// Exit codes (also documented in the README and in `abrevo schema`).
pub mod exit {
    pub const OK: i32 = 0;
    /// API or local error (bad request, I/O, incomplete export...).
    pub const ERROR: i32 = 1;
    /// Usage error: bad flag value, unknown field, conflicting options.
    pub const USAGE: i32 = 2;
    /// Key rejected, IP not authorised, or permission denied.
    pub const AUTH: i32 = 3;
    /// The requested object does not exist.
    pub const NOT_FOUND: i32 = 4;
    /// Still rate limited after the built-in retries.
    pub const RATE_LIMITED: i32 = 5;
    /// Could not reach the API.
    pub const NETWORK: i32 = 6;
}

#[derive(Debug, Clone, PartialEq)]
pub struct Failure {
    /// What happened (and, when relevant, what was NOT done).
    pub message: String,
    /// The exact next step.
    pub hint: Option<String>,
    pub code: i32,
}

impl Failure {
    pub fn new(code: i32, message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            hint: None,
            code,
        }
    }

    pub fn usage(message: impl Into<String>) -> Self {
        Self::new(exit::USAGE, message)
    }

    pub fn local(message: impl Into<String>) -> Self {
        Self::new(exit::ERROR, message)
    }

    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// Prefixes the message with context ("page 3 of contacts: ...").
    pub fn context(mut self, ctx: impl fmt::Display) -> Self {
        self.message = format!("{ctx}: {}", self.message);
        self
    }

    /// The lines printed to stderr: `error: ...` and optionally `hint: ...`.
    pub fn render(&self) -> String {
        match &self.hint {
            Some(h) => format!("error: {}\nhint: {h}", self.message),
            None => format!("error: {}", self.message),
        }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

pub type Result<T> = std::result::Result<T, Failure>;

/// Levenshtein distance, for "did you mean" suggestions.
pub fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.to_lowercase().chars().collect();
    let b: Vec<char> = b.to_lowercase().chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1; b.len() + 1];
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            cur[j + 1] = (prev[j] + cost).min(prev[j + 1] + 1).min(cur[j] + 1);
        }
        prev = cur;
    }
    prev[b.len()]
}

/// The closest candidate within a small distance, if any.
pub fn did_you_mean<'a>(
    input: &str,
    candidates: impl IntoIterator<Item = &'a str>,
) -> Option<&'a str> {
    let limit = (input.chars().count() / 3).max(2);
    candidates
        .into_iter()
        .map(|c| (edit_distance(input, c), c))
        .filter(|(d, _)| *d <= limit)
        .min_by_key(|(d, _)| *d)
        .map(|(_, c)| c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn render_has_error_then_hint() {
        let f = Failure::usage("bad").hint("do this");
        assert_eq!(f.render(), "error: bad\nhint: do this");
        assert_eq!(Failure::local("x").render(), "error: x");
    }

    #[test]
    fn suggests_close_names_only() {
        assert_eq!(did_you_mean("emial", ["email", "id"]), Some("email"));
        assert_eq!(did_you_mean("zzzzzz", ["email", "id"]), None);
    }

    proptest! {
        #[test]
        fn distance_is_symmetric_and_zero_on_self(a in "[a-zA-Z]{0,12}", b in "[a-zA-Z]{0,12}") {
            prop_assert_eq!(edit_distance(&a, &b), edit_distance(&b, &a));
            prop_assert_eq!(edit_distance(&a, &a), 0);
        }
    }
}
