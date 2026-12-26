# GitHub REST API, OAuth apps, personal access tokens and webhooks

- Read: 2026-12-26.
- Docs:
  - Issues REST API: `https://docs.github.com/en/rest/issues/issues`
  - Authorizing OAuth apps: `https://docs.github.com/en/apps/oauth-apps/building-oauth-apps/authorizing-oauth-apps`
  - Validating webhook deliveries: `https://docs.github.com/en/webhooks/using-webhooks/validating-webhook-deliveries`

## API version and addresses

GitHub REST API `https://api.github.com` (version header `X-GitHub-Api-Version` is not sent by the old program; endpoints used are stable). OAuth web flow `https://github.com/login/oauth/authorize`, token `https://github.com/login/oauth/access_token`. Device/pat tokens use `Authorization: token <token>`.

## What we use

- OAuth connector: authorize scopes `repo issues:read issues:write user:email`, exchange code with client id/secret; `GET /user` test; `GET /user/repos` and `GET /repos/{owner}/{repo}/issues?state=open&per_page=100` import issues; skip pull requests.
- Personal access token connector (`github_connector`): `GET /user` test; `GET /repos/{owner}/{repo}/issues?state=open&per_page=50` import; label filter; tasks get priority high for bug/critical, medium for enhancement, low otherwise.
- Webhooks: signature header `X-Hub-Signature-256` = `sha256=` + HMAC-SHA256(secret, raw body), event header `X-GitHub-Event`. Events: ping, issues with actions opened, assigned, closed. The PAT connector tries every active row until one secret matches; no match answers 401.

## Limits and error replies

401 bad token; 403 rate limit or scope; 404 missing repository; 422 validation; 429/5xx retry with backoff. GitHub sends `X-RateLimit-Remaining` and `X-RateLimit-Reset`; unauthenticated requests are limited more tightly. Webhooks want a reply within 10 seconds.

## Where the docs leave a doubt

The docs recommend `application/vnd.github+json`; the old OAuth connector sends `vnd.github.v3+json` and `Authorization: token`; the PAT connector sends `vnd.github+json` and `User-Agent: TimeWillBill-GitHubConnector`. Both are documented forms.
