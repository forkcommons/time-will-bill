# Jira Cloud REST API v3, OAuth 2.0 and webhooks

- Read: 2026-12-26.
- Docs:
  - Issue search: `https://developer.atlassian.com/cloud/jira/platform/rest/v3/api-group-issue-search/`
  - Issues (create, edit, get): `https://developer.atlassian.com/cloud/jira/platform/rest/v3/api-group-issues/`
  - OAuth 2.0 3LO apps: `https://developer.atlassian.com/cloud/jira/platform/oauth-2-3lo-apps/`
  - Webhooks: `https://developer.atlassian.com/cloud/jira/platform/webhooks/`

## API version and addresses

Jira Cloud REST API v3 (`{site}/rest/api/3`), OAuth 2.0 3LO. The old program posts the token exchange to `{site}/plugins/servlet/oauth/token`; it is kept for compatibility with its configured site.

## What we use

- Authorize with `client_id`, `redirect_uri`, `response_type=code`, `scope=read:jira-work write:jira-work offline_access`, `state`.
- `GET /rest/api/3/myself` for the connection test.
- `GET /rest/api/3/search?jql=...&maxResults=100&fields=summary,description,status,assignee,project,created,updated` to list issues; default JQL `assignee = currentUser() AND status != Done ORDER BY updated DESC`; incremental adds `AND updated >= -7d`.
- `GET /rest/api/3/issue/{key}` for one issue from a webhook; description is read from ADF (`content[0].content[0].text`).
- Webhook signatures: `X-Hub-Signature-256`, `X-Atlassian-Webhook-Signature` or `X-Hub-Signature` with HMAC-SHA256 of the raw body; a delivery without a valid signature (or with no `webhook_secret` configured) is refused. Events `jira:issue_created` and `jira:issue_updated` sync the issue when `auto_sync` is on.

## Limits and error replies

401 renews the token once; 403 missing scope; 404 unknown issue; 429/5xx retry with backoff. Jira issue keys match `PROJECT-NUMBER`. Webhooks expect a fast 2xx answer.

## Where the docs leave a doubt

Jira Cloud uses the `https://auth.atlassian.com/oauth/token` token endpoint in current docs; the old connector used the site path, so both the site path in the old program and the documented path are mentioned here. The code keeps the old site path to match its configured site.
