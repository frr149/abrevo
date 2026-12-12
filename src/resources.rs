//! The resources abrevo can list: endpoint, page size, default columns and the
//! fields the Brevo spec documents. One table drives the listings, `--fields`
//! validation and `abrevo schema`, so they cannot disagree.

pub struct Resource {
    /// Name used in `abrevo schema <name>`.
    pub name: &'static str,
    /// The command that lists it.
    pub command: &'static str,
    pub endpoint: &'static str,
    /// Key holding the rows in the response.
    pub items_key: &'static str,
    /// Max `limit` per request (0 = endpoint is not paginated).
    pub page_max: u32,
    pub default_columns: &'static [&'static str],
    /// Fields documented in Brevo's OpenAPI spec (spec/SOURCE.md).
    pub fields: &'static [&'static str],
    /// Prefix that accepts any sub-field (contact attributes).
    pub dynamic_prefix: Option<&'static str>,
    /// Command that dumps everything, if any.
    pub export: Option<&'static str>,
}

const CONTACT_FIELDS: &[&str] = &[
    "id",
    "email",
    "emailBlacklisted",
    "smsBlacklisted",
    "whatsappBlacklisted",
    "createdAt",
    "modifiedAt",
    "listIds",
    "listUnsubscribed",
    "attributes",
    "consentGroups",
];
const CONTACT_COLUMNS: &[&str] = &[
    "id",
    "email",
    "emailBlacklisted",
    "smsBlacklisted",
    "listIds",
    "listUnsubscribed",
    "modifiedAt",
];

pub const RESOURCES: &[Resource] = &[
    Resource {
        name: "contacts",
        command: "abrevo contacts list",
        endpoint: "GET /contacts",
        items_key: "contacts",
        page_max: 1000,
        default_columns: CONTACT_COLUMNS,
        fields: CONTACT_FIELDS,
        dynamic_prefix: Some("attributes."),
        export: Some("abrevo export contacts --out contacts.jsonl"),
    },
    Resource {
        name: "list-contacts",
        command: "abrevo lists contacts <id>",
        endpoint: "GET /contacts/lists/{id}/contacts",
        items_key: "contacts",
        page_max: 500,
        default_columns: CONTACT_COLUMNS,
        fields: CONTACT_FIELDS,
        dynamic_prefix: Some("attributes."),
        export: Some("abrevo export contacts --list <id> --out contacts.jsonl"),
    },
    Resource {
        name: "lists",
        command: "abrevo lists list",
        endpoint: "GET /contacts/lists",
        items_key: "lists",
        page_max: 50,
        default_columns: &[
            "id",
            "name",
            "folderId",
            "totalSubscribers",
            "totalBlacklisted",
            "uniqueSubscribers",
        ],
        fields: &[
            "id",
            "name",
            "folderId",
            "totalSubscribers",
            "totalBlacklisted",
            "uniqueSubscribers",
        ],
        dynamic_prefix: None,
        export: None,
    },
    Resource {
        name: "folders",
        command: "abrevo folders list",
        endpoint: "GET /contacts/folders",
        items_key: "folders",
        page_max: 50,
        default_columns: &[
            "id",
            "name",
            "totalSubscribers",
            "totalBlacklisted",
            "uniqueSubscribers",
        ],
        fields: &[
            "id",
            "name",
            "totalSubscribers",
            "totalBlacklisted",
            "uniqueSubscribers",
        ],
        dynamic_prefix: None,
        export: None,
    },
    Resource {
        name: "attributes",
        command: "abrevo attributes list",
        endpoint: "GET /contacts/attributes",
        items_key: "attributes",
        page_max: 0,
        default_columns: &["name", "category", "type", "enumeration"],
        fields: &[
            "name",
            "category",
            "type",
            "enumeration",
            "multiCategoryOptions",
            "calculatedValue",
        ],
        dynamic_prefix: None,
        export: None,
    },
    Resource {
        name: "segments",
        command: "abrevo segments list",
        endpoint: "GET /contacts/segments",
        items_key: "segments",
        page_max: 50,
        default_columns: &["id", "segmentName", "categoryName", "updatedAt"],
        fields: &["id", "segmentName", "categoryName", "updatedAt"],
        dynamic_prefix: None,
        export: None,
    },
    Resource {
        name: "blocked",
        command: "abrevo blocked list",
        endpoint: "GET /smtp/blockedContacts",
        items_key: "contacts",
        page_max: 100,
        default_columns: &["email", "reason.code", "senderEmail", "blockedAt"],
        fields: &[
            "email",
            "reason",
            "reason.code",
            "reason.message",
            "senderEmail",
            "blockedAt",
        ],
        dynamic_prefix: None,
        export: Some("abrevo export blocked --out blocked.jsonl"),
    },
    Resource {
        name: "campaigns",
        command: "abrevo campaigns list",
        endpoint: "GET /emailCampaigns",
        items_key: "campaigns",
        page_max: 100,
        default_columns: &[
            "id",
            "name",
            "type",
            "status",
            "subject",
            "sentDate",
            "modifiedAt",
        ],
        fields: &[
            "id",
            "name",
            "type",
            "status",
            "subject",
            "subjectA",
            "subjectB",
            "previewText",
            "scheduledAt",
            "sentDate",
            "createdAt",
            "modifiedAt",
            "sender",
            "replyTo",
            "toField",
            "tag",
            "tags",
            "recipients",
            "statistics",
            "abTesting",
            "recurring",
            "shareLink",
            "testSent",
            "header",
            "footer",
            "mirrorActive",
            "utmCampaignValue",
            "utmSource",
            "utmMedium",
            "utmContent",
            "utmTerm",
            "utmId",
            "attachmentFile",
            "returnBounce",
            "sendAtBestTime",
            "splitRule",
            "winnerCriteria",
            "winnerDelay",
            "inlineImageActivation",
            "emailExpirationDate",
        ],
        dynamic_prefix: None,
        export: None,
    },
    Resource {
        name: "webhooks",
        command: "abrevo webhooks list",
        endpoint: "GET /webhooks",
        items_key: "webhooks",
        page_max: 0,
        default_columns: &["id", "type", "url", "events", "description", "modifiedAt"],
        fields: &[
            "id",
            "type",
            "url",
            "events",
            "description",
            "createdAt",
            "modifiedAt",
            "batched",
            "domain",
            "auth",
            "headers",
        ],
        dynamic_prefix: None,
        export: None,
    },
    Resource {
        name: "senders",
        command: "abrevo senders list",
        endpoint: "GET /senders",
        items_key: "senders",
        page_max: 0,
        default_columns: &["id", "name", "email", "active"],
        fields: &["id", "name", "email", "active", "ips"],
        dynamic_prefix: None,
        export: None,
    },
];

pub fn find(name: &str) -> Option<&'static Resource> {
    RESOURCES.iter().find(|r| r.name == name)
}

pub fn by_name(name: &str) -> &'static Resource {
    find(name).unwrap_or_else(|| panic!("unknown resource {name}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_columns_are_documented_fields() {
        for r in RESOURCES {
            for c in r.default_columns {
                assert!(
                    r.fields.contains(c),
                    "{}: default column {c} not in fields",
                    r.name
                );
            }
        }
    }

    #[test]
    fn names_are_unique() {
        let mut names: Vec<_> = RESOURCES.iter().map(|r| r.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), RESOURCES.len());
    }
}
