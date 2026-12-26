# Asana REST API and OAuth 2.0

- Read: 2026-12-26.
- Docs:
  - Get projects: `https://developers.asana.com/reference/getprojects`
  - Get tasks in a project: `https://developers.asana.com/reference/gettasks`
  - Get a task: `https://developers.asana.com/reference/gettask`
  - OAuth: `https://developers.asana.com/docs/oauth`

## API version and addresses

Asana API `https://app.asana.com/api/1.0`, OAuth 2.0 (`/-/oauth_authorize`, `/oauth_token`).

## What we use

- Authorize with `client_id`, `redirect_uri`, `response_type=code`, `state`; exchange and refresh with form body client id, secret, grant_type, code/refresh_token. `/users/me` fills user info.
- `GET /users/me` for the connection test.
- `GET /projects?workspace={gid}&opt_fields=name,notes,archived` and `GET /projects/{gid}/tasks?opt_fields=name,notes,completed,due_on`, then `GET /tasks/{gid}?opt_fields=name,notes,completed,due_on,assignee`.

## Limits and error replies

401 refresh; 403 missing scope; 404 missing object; 429 returns `Retry-After`; 5xx retry. Responses wrap data in `data`; `opt_fields` limits the fields returned.

## Where the docs leave a doubt

The old connector ignored the saved `project_gids` filter and `sync_completed`; this build keeps the old behaviour (documented here) so no function is invented.
