# GitLab REST API, OAuth 2.0 and webhooks

- Read: 2026-12-26.
- Docs:
  - REST API overview: `https://docs.gitlab.com/api/rest/`
  - Issues API: `https://docs.gitlab.com/api/issues/`
  - OAuth 2.0: `https://docs.gitlab.com/api/oauth2/`

## API version and addresses

GitLab REST API v4 (`{instance}/api/v4`), OAuth 2.0 (`{instance}/oauth/authorize`, `{instance}/oauth/token`). The instance defaults to `https://gitlab.com`.

## What we use

- Authorize scopes `api read_user read_repository write_repository`; exchange and refresh with form body; `/api/v4/user` fills user info and tests the token.
- `GET /api/v4/projects?membership=true&per_page=100`, `GET /api/v4/projects/{id}` and `GET /api/v4/projects/{id}/issues?state=opened&per_page=100`.
- Issues map to tasks named `#<iid>: <title>`; closed or merged is done, otherwise todo. Webhook secret is kept for the generic webhook door.

## Limits and error replies

401 refresh; 403 missing scope; 404 project/issue missing; 429 `Retry-After`; 5xx retry. Project ids can be numeric ids, which is what the old connector stored.

## Where the docs leave a doubt

GitLab webhooks send `X-Gitlab-Token` rather than an HMAC in the old connector; the old program did not install a dedicated GitLab webhook handler, so the generic webhook records it only when a connector accepts the payload. This build keeps that behaviour.
