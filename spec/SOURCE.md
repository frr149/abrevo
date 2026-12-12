# Brevo API specification used by abrevo

abrevo v1 was written against Brevo's published OpenAPI document:

- URL: https://api.brevo.com/v3/swagger_definition_v3.yml
- `openapi: 3.0.1`, `info.version: 3.0.0`
- Fetched: 2026-12-12
- sha256: `404f4428f7b8548817e8bb41dc42901682353f489a6da8cd906eb05e9a372a61`

The file is not vendored (1.4 MB, mostly endpoints abrevo does not use). To
check for drift, download it again and compare the hash; then compare the
endpoints below against `src/resources.rs`.

Endpoints used (all `GET`):

- `/account`
- `/contacts` (limit ≤ 1000), `/contacts/{identifier}` (`identifierType`)
- `/contacts/lists` (≤ 50), `/contacts/lists/{listId}`, `/contacts/lists/{listId}/contacts` (≤ 500)
- `/contacts/folders` (≤ 50), `/contacts/attributes`, `/contacts/segments` (≤ 50)
- `/smtp/blockedContacts` (≤ 100; `startDate`/`endDate` are whole days and go together)
- `/emailCampaigns` (≤ 100), `/emailCampaigns/{campaignId}`
- `/webhooks` (`type`: marketing, transactional, inbound), `/senders`

Reason codes for blocked contacts (`reason.code`): `unsubscribedViaMA`,
`unsubscribedViaEmail`, `adminBlocked`, `unsubscribedViaApi`, `hardBounce`,
`contactFlaggedAsSpam`.
