//! In-memory stand-in for the Brevo API used by unit tests. Fixtures are
//! synthetic (example.com) and shaped like the OpenAPI spec responses.

use crate::client::{Api, ApiError};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::HashMap;

/// Recorded calls: (path, query).
pub type Calls = RefCell<Vec<(String, Vec<(String, String)>)>>;

pub struct FakeApi {
    contacts: Vec<Value>,
    routes: HashMap<String, Result<Value, ApiError>>,
    fail_at: Option<(u64, ApiError)>,
    pub calls: Calls,
}

/// Synthetic contact number `i` (1-based): every 10th is blocklisted.
pub fn contact(i: u64) -> Value {
    json!({
        "id": i,
        "email": format!("user{i}@example.com"),
        "emailBlacklisted": i.is_multiple_of(10),
        "smsBlacklisted": false,
        "whatsappBlacklisted": false,
        "createdAt": "2026-01-02T10:00:00.000+01:00",
        "modifiedAt": "2026-02-03T10:00:00.000+01:00",
        "listIds": [2, 7],
        "listUnsubscribed": if i.is_multiple_of(7) { json!([3]) } else { json!([]) },
        "attributes": {"FIRSTNAME": format!("Name{i}"), "OPT_IN": true}
    })
}

impl FakeApi {
    pub fn new() -> Self {
        Self {
            contacts: vec![],
            routes: HashMap::new(),
            fail_at: None,
            calls: RefCell::new(vec![]),
        }
    }

    pub fn with_contacts(n: u64) -> Self {
        let mut f = Self::new();
        f.contacts = (1..=n).map(contact).collect();
        f
    }

    pub fn route(mut self, path: &str, resp: Result<Value, ApiError>) -> Self {
        self.routes.insert(path.to_string(), resp);
        self
    }

    pub fn fail_at_offset(mut self, offset: u64, e: ApiError) -> Self {
        self.fail_at = Some((offset, e));
        self
    }
}

impl Default for FakeApi {
    fn default() -> Self {
        Self::new()
    }
}

fn q<'a>(query: &'a [(String, String)], k: &str) -> Option<&'a str> {
    query
        .iter()
        .find(|(key, _)| key == k)
        .map(|(_, v)| v.as_str())
}

impl Api for FakeApi {
    fn get(&self, path: &str, query: &[(String, String)]) -> Result<Value, ApiError> {
        self.calls
            .borrow_mut()
            .push((path.to_string(), query.to_vec()));
        if let Some(r) = self.routes.get(path) {
            return r.clone();
        }
        if path == "/contacts" || path.ends_with("/contacts") {
            let offset: u64 = q(query, "offset").and_then(|v| v.parse().ok()).unwrap_or(0);
            let limit: u64 = q(query, "limit").and_then(|v| v.parse().ok()).unwrap_or(50);
            if let Some((at, e)) = &self.fail_at
                && offset >= *at
            {
                return Err(e.clone());
            }
            if self.contacts.is_empty() {
                return Ok(json!({}));
            }
            let page: Vec<Value> = self
                .contacts
                .iter()
                .skip(offset as usize)
                .take(limit as usize)
                .cloned()
                .collect();
            return Ok(json!({"contacts": page, "count": self.contacts.len()}));
        }
        Err(ApiError::NotFound {
            path: path.to_string(),
            message: "no fake route".into(),
        })
    }
}
