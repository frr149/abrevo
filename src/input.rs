//! Input normalisation: accept what is unambiguous, reject the rest with the
//! accepted values. Never silently drop or reinterpret an explicit value.

use crate::error::{Failure, Result, did_you_mean};
use crate::resources::Resource;
use chrono::{DateTime, NaiveDate, SecondsFormat, Utc};

/// `--modified-since` / `--created-since`: a day (`YYYY-MM-DD`, read as
/// 00:00 UTC) or an RFC 3339 instant with offset. Returns the UTC form Brevo
/// documents (`YYYY-MM-DDTHH:mm:ss.SSSZ`).
pub fn instant(flag: &str, raw: &str) -> Result<String> {
    let s = raw.trim();
    if let Ok(d) = NaiveDate::parse_from_str(s, "%Y-%m-%d") {
        let dt = d.and_hms_opt(0, 0, 0).expect("midnight exists").and_utc();
        return Ok(dt.to_rfc3339_opts(SecondsFormat::Millis, true));
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
        return Ok(dt
            .with_timezone(&Utc)
            .to_rfc3339_opts(SecondsFormat::Millis, true));
    }
    let hint = if s.contains('T') {
        format!("add a time zone: {flag} {s}Z (UTC) or {flag} {s}+01:00")
    } else {
        format!("use {flag} 2026-01-31 (00:00 UTC) or {flag} 2026-01-31T09:00:00+01:00")
    };
    Err(Failure::usage(format!(
        "{flag} {raw:?} is not an ISO-8601 date or date-time with offset"
    ))
    .hint(hint))
}

/// `--since` / `--until` for blocked contacts: Brevo filters whole days.
pub fn day(flag: &str, raw: &str) -> Result<NaiveDate> {
    let s = raw.trim();
    NaiveDate::parse_from_str(s, "%Y-%m-%d").map_err(|_| {
        Failure::usage(format!("{flag} {raw:?} is not a day (YYYY-MM-DD)")).hint(format!(
            "this endpoint filters whole days: {flag} 2026-01-31"
        ))
    })
}

/// `--since`/`--until` pair for endpoints that need both: `--since` alone runs
/// until today (UTC); `--until` alone is rejected (no implicit start).
pub fn day_range(
    since: Option<&str>,
    until: Option<&str>,
    today: NaiveDate,
) -> Result<Option<(NaiveDate, NaiveDate)>> {
    match (since, until) {
        (None, None) => Ok(None),
        (None, Some(_)) => Err(
            Failure::usage("--until needs --since (Brevo requires both dates)")
                .hint("add --since YYYY-MM-DD"),
        ),
        (Some(s), u) => {
            let s = day("--since", s)?;
            let u = match u {
                Some(u) => day("--until", u)?,
                None => today,
            };
            if s > u {
                return Err(Failure::usage(format!("--since {s} is after --until {u}")));
            }
            Ok(Some((s, u)))
        }
    }
}

/// Brevo's reason codes for blocked/unsubscribed transactional contacts.
pub const REASON_CODES: &[&str] = &[
    "unsubscribedViaMA",
    "unsubscribedViaEmail",
    "adminBlocked",
    "unsubscribedViaApi",
    "hardBounce",
    "contactFlaggedAsSpam",
];

/// Normalises `--reason`: exact codes in any case/punctuation, plus a few
/// unambiguous aliases. "unsubscribed" is ambiguous (three codes) → error.
pub fn reason(raw: &str) -> Result<&'static str> {
    let k: String = raw
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_lowercase();
    if let Some(code) = REASON_CODES.iter().find(|c| c.to_lowercase() == k) {
        return Ok(code);
    }
    let alias = match k.as_str() {
        "hard" | "bounce" | "hardbounced" | "bounced" => Some("hardBounce"),
        "spam" | "complaint" | "spamcomplaint" | "flaggedasspam" => Some("contactFlaggedAsSpam"),
        "admin" | "blocked" | "blockedbyadmin" => Some("adminBlocked"),
        "ma" | "automation" | "marketingautomation" => Some("unsubscribedViaMA"),
        "email" | "link" | "unsubscribelink" => Some("unsubscribedViaEmail"),
        "api" => Some("unsubscribedViaApi"),
        _ => None,
    };
    if let Some(a) = alias {
        return Ok(a);
    }
    let accepted = REASON_CODES.join(", ");
    if k.starts_with("unsub") {
        return Err(Failure::usage(format!("--reason {raw:?} is ambiguous: Brevo has three unsubscribe codes"))
            .hint("pick one: unsubscribedViaEmail (the link in an email), unsubscribedViaMA (automation), unsubscribedViaApi"));
    }
    let mut f = Failure::usage(format!("--reason {raw:?} is not a Brevo reason code"));
    f = match did_you_mean(raw, REASON_CODES.iter().copied()) {
        Some(s) => f.hint(format!("did you mean {s}? accepted: {accepted}")),
        None => f.hint(format!("accepted: {accepted}")),
    };
    Err(f)
}

/// How to look a contact up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum IdKind {
    Email,
    Id,
    ExtId,
    Phone,
}

impl IdKind {
    pub fn api_value(self) -> &'static str {
        match self {
            IdKind::Email => "email_id",
            IdKind::Id => "contact_id",
            IdKind::ExtId => "ext_id",
            IdKind::Phone => "phone_id",
        }
    }
}

/// Infers the identifier kind: digits → contact id, `@` → email. Anything else
/// needs an explicit `--by` (no guessing between ext id and phone).
pub fn contact_identifier(raw: &str, by: Option<IdKind>) -> Result<IdKind> {
    let s = raw.trim();
    if s.is_empty() {
        return Err(Failure::usage("empty contact identifier")
            .hint("pass an email or a numeric contact id"));
    }
    if let Some(k) = by {
        return Ok(k);
    }
    if s.chars().all(|c| c.is_ascii_digit()) {
        Ok(IdKind::Id)
    } else if s.contains('@') {
        Ok(IdKind::Email)
    } else {
        Err(Failure::usage(format!(
            "{raw:?} is neither an email nor a numeric contact id"
        ))
        .hint("for an EXT_ID or SMS number add --by ext-id or --by phone"))
    }
}

/// Percent-encodes one URL path segment (RFC 3986 unreserved chars kept).
pub fn encode_segment(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Parses `--fields a,b,c` (or `all`). Duplicates and empties are rejected.
pub fn fields(raw: &str) -> Result<Option<Vec<String>>> {
    let raw = raw.trim();
    if raw.eq_ignore_ascii_case("all") {
        return Ok(None);
    }
    let mut out: Vec<String> = Vec::new();
    for f in raw.split(',').map(str::trim) {
        if f.is_empty() {
            return Err(
                Failure::usage(format!("--fields {raw:?} has an empty name"))
                    .hint("separate names with commas: --fields id,email"),
            );
        }
        if out.iter().any(|o| o == f) {
            return Err(Failure::usage(format!("--fields lists {f:?} twice")));
        }
        out.push(f.to_string());
    }
    Ok(Some(out))
}

/// Checks requested fields exist: documented in the spec, present in the
/// fetched rows, or (for `attributes.X`) a known contact attribute. An unknown
/// name is an error, never a column of nulls.
pub fn check_fields(
    requested: &[String],
    res: &Resource,
    rows: &[serde_json::Value],
    attributes: &[String],
) -> Result<()> {
    for f in requested {
        let documented = res.fields.contains(&f.as_str());
        let present = rows.iter().any(|r| crate::output::lookup(r, f).is_some());
        let dynamic_ok = res
            .dynamic_prefix
            .and_then(|p| f.strip_prefix(p))
            .is_some_and(|name| attributes.iter().any(|a| a == name));
        if documented || present || dynamic_ok {
            continue;
        }
        let mut candidates: Vec<String> = res.fields.iter().map(|s| s.to_string()).collect();
        if let Some(p) = res.dynamic_prefix {
            candidates.extend(attributes.iter().map(|a| format!("{p}{a}")));
        }
        let suggestion = did_you_mean(f, candidates.iter().map(String::as_str));
        let mut hint = match suggestion {
            Some(s) => format!("did you mean {s}? "),
            None => String::new(),
        };
        hint.push_str(&format!("see every field: abrevo schema {}", res.name));
        if res.dynamic_prefix.is_some() {
            hint.push_str("; contact attributes: abrevo attributes list");
        }
        return Err(Failure::usage(format!("unknown field {f:?} for {}", res.name)).hint(hint));
    }
    Ok(())
}

/// Validates a contacts `--filter` (Brevo accepts `equals(ATTR,value)` only)
/// and returns the attribute name it references.
pub fn filter_attribute(raw: &str) -> Result<String> {
    let s = raw.trim();
    let inner = s
        .strip_prefix("equals(")
        .and_then(|r| r.strip_suffix(')'))
        .ok_or_else(|| {
            Failure::usage(format!(
                "--filter {raw:?} is not of the form equals(ATTRIBUTE,value)"
            ))
            .hint("Brevo only supports equals: --filter 'equals(FIRSTNAME,\"Ana\")'")
        })?;
    let name = inner.split(',').next().unwrap_or("").trim();
    if name.is_empty() || !inner.contains(',') {
        return Err(
            Failure::usage(format!("--filter {raw:?} needs an attribute and a value"))
                .hint("example: --filter 'equals(OPT_IN,true)'"),
        );
    }
    Ok(name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn instants() {
        assert_eq!(
            instant("--x", "2026-03-01").unwrap(),
            "2026-03-01T00:00:00.000Z"
        );
        assert_eq!(
            instant("--x", "2026-03-01T10:00:00+02:00").unwrap(),
            "2026-03-01T08:00:00.000Z"
        );
        let e = instant("--x", "2026-03-01T10:00:00").unwrap_err();
        assert!(e.hint.unwrap().contains("time zone"));
        assert!(instant("--x", "yesterday").is_err());
    }

    #[test]
    fn day_ranges() {
        let today = NaiveDate::from_ymd_opt(2026, 6, 1).unwrap();
        assert_eq!(day_range(None, None, today).unwrap(), None);
        let (s, u) = day_range(Some("2026-01-01"), None, today).unwrap().unwrap();
        assert_eq!((s.to_string(), u), ("2026-01-01".to_string(), today));
        assert!(day_range(None, Some("2026-01-01"), today).is_err());
        assert!(day_range(Some("2026-02-01"), Some("2026-01-01"), today).is_err());
        assert!(
            day_range(Some("2026-02-01T00:00:00Z"), None, today)
                .unwrap_err()
                .hint
                .unwrap()
                .contains("whole days")
        );
    }

    #[test]
    fn reasons() {
        assert_eq!(reason("hard-bounce").unwrap(), "hardBounce");
        assert_eq!(reason("SPAM").unwrap(), "contactFlaggedAsSpam");
        assert_eq!(reason("admin").unwrap(), "adminBlocked");
        assert!(
            reason("unsubscribed")
                .unwrap_err()
                .message
                .contains("ambiguous")
        );
        assert!(
            reason("hardBonce")
                .unwrap_err()
                .hint
                .unwrap()
                .contains("did you mean hardBounce")
        );
    }

    #[test]
    fn identifiers() {
        assert_eq!(contact_identifier("42", None).unwrap(), IdKind::Id);
        assert_eq!(
            contact_identifier("a@example.com", None).unwrap(),
            IdKind::Email
        );
        assert!(contact_identifier("ABC-1", None).is_err());
        assert_eq!(
            contact_identifier("ABC-1", Some(IdKind::ExtId)).unwrap(),
            IdKind::ExtId
        );
    }

    #[test]
    fn field_lists() {
        assert_eq!(fields("all").unwrap(), None);
        assert_eq!(
            fields("id, email").unwrap(),
            Some(vec!["id".into(), "email".into()])
        );
        assert!(fields("id,,email").is_err());
        assert!(fields("id,id").is_err());
    }

    #[test]
    fn unknown_field_suggests() {
        let res = crate::resources::by_name("contacts");
        let e = check_fields(&["emial".into()], res, &[], &[]).unwrap_err();
        assert!(e.hint.unwrap().contains("did you mean email"));
        check_fields(
            &["attributes.FIRSTNAME".into()],
            res,
            &[],
            &["FIRSTNAME".into()],
        )
        .unwrap();
        let e = check_fields(
            &["attributes.FRISTNAME".into()],
            res,
            &[],
            &["FIRSTNAME".into()],
        )
        .unwrap_err();
        assert!(e.hint.unwrap().contains("attributes.FIRSTNAME"));
    }

    #[test]
    fn filters() {
        assert_eq!(filter_attribute("equals(OPT_IN,true)").unwrap(), "OPT_IN");
        assert!(filter_attribute("contains(X,1)").is_err());
        assert!(filter_attribute("equals(X)").is_err());
    }

    proptest! {
        #[test]
        fn instant_output_is_utc_and_same_instant(secs in 0i64..4_000_000_000, off_min in -720i32..840) {
            let off = chrono::FixedOffset::east_opt(off_min * 60).unwrap();
            let dt = DateTime::from_timestamp(secs, 0).unwrap().with_timezone(&off);
            let out = instant("--x", &dt.to_rfc3339()).unwrap();
            prop_assert!(out.ends_with('Z'));
            prop_assert_eq!(DateTime::parse_from_rfc3339(&out).unwrap().timestamp(), secs);
        }

        #[test]
        fn reason_output_is_always_canonical(s in "[A-Za-z -]{0,24}") {
            if let Ok(code) = reason(&s) { prop_assert!(REASON_CODES.contains(&code)); }
        }

        #[test]
        fn canonical_codes_any_case(i in 0usize..6, upper in any::<bool>()) {
            let c = REASON_CODES[i];
            let input = if upper { c.to_uppercase() } else { c.to_lowercase() };
            prop_assert_eq!(reason(&input).unwrap(), c);
        }

        #[test]
        fn encoded_segment_is_url_safe(s in "\\PC{0,30}") {
            let e = encode_segment(&s);
            prop_assert!(e.chars().all(|c| c.is_ascii_alphanumeric() || "-._~%".contains(c)));
        }
    }
}
