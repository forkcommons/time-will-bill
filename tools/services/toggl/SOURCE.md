# Toggl Track API (used by the Toggl import)

Read on 2026-12-26. Public documentation only; no account was made and no request was sent to the
service apart from reading its docs.

## Documents read
- https://engineering.toggl.com/docs/track/ (index, redirects to `/docs/track/`)
- https://engineering.toggl.com/docs/track/authentication/ (HTTP Basic Auth)
- https://engineering.toggl.com/docs/track/api/time_entries/ (time entries, `GET /api/v9/me/time_entries`)
- https://engineering.toggl.com/docs/track/api/projects/ (projects, `GET /api/v9/workspaces/{workspace_id}/projects`)
- https://engineering.toggl.com/docs/track/openapi/ (machine-readable Swagger 2.0 file
  `https://engineering.toggl.com/assets/files/api-3d4934b9586001369ca38810da2c304d.json`, host
  `api.track.toggl.com`, basePath `/api/v9`)

API version: v9 (`https://api.track.toggl.com/api/v9`).

## What the import uses
- Authentication: HTTP Basic. The user name is the personal API token and the password is the literal
  `api_token`: `Authorization: Basic base64("<token>:api_token")`. The docs also allow e-mail + password.
  Header `Content-Type: application/json` is sent as in every documented example.
- `GET /api/v9/me/time_entries` with query `start_date` and `end_date` (`YYYY-MM-DD`). The response is
  a JSON array of time entries. Fields used: `id`, `start`, `stop`, `duration` (seconds; a running
  entry is negative, preferably -1), `project_id` (and the legacy `pid`), `project_name`,
  `description`, `tags` (array of strings), `billable`, `workspace_id`.
- `GET /api/v9/workspaces/{workspace_id}/projects` with a numeric `workspace_id`. The response is a
  JSON array of projects. Fields used: `id`, `name`, `client_name`, `billable`.

## Limits and error replies in the docs
- Time entries: `200` array; `403` the user may not see the resource; `500` internal error.
- Projects: `200` array; `403`; `500`. The Swagger file also lists many optional query filters.
- Authentication docs: a failed sign-in gives HTTP `403`.
- The docs do not state a rate limit (no `429`), a paging parameter for these two lists, token expiry or
  refresh, `401`, `404` or `409` for these endpoints. Those cases are therefore not part of the
  stand-in for this service; the request is treated as an error and the import is marked failed.
- The docs say `start_date` and `end_date` are "to be used with" each other and accept `YYYY-MM-DD`
  or RFC 3339.

## Doubts
- The old program sent the raw token as the Basic credential (`Basic <token>`), which does not match
  the authentication page; this area follows the documentation (`token:api_token`).
- The Swagger file lists `name`, `page`, `sort_field`, `sort_order`, `only_templates` as required query
  parameters for `GET /workspaces/{workspace_id}/projects`, while the prose page shows the call
  without them. The import sends no query parameters, as the prose page shows.
- The prose says running entries have a negative duration; the import skips entries with
  `duration < 0`, as the old program did.
- Project `client_name` is listed in the response schema; it may be empty. The import falls back to
  the project name as the client name.
