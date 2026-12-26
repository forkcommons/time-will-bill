# Microsoft identity platform OAuth 2.0 (authorization code flow)

- Read: 2026-12-26.
- Doc: `https://learn.microsoft.com/en-us/entra/identity-platform/v2-oauth2-auth-code-flow`
  (Microsoft identity platform and OAuth 2.0 authorization code flow, v2.0 endpoint).
- Permissions reference checked via `https://learn.microsoft.com/en-us/graph/permissions-reference`
  for the delegated scopes below.
- Endpoints used (`{tenant}` = tenant setting, or `common`):
  - Authorize: `https://login.microsoftonline.com/{tenant}/oauth2/v2.0/authorize`
  - Token: `https://login.microsoftonline.com/{tenant}/oauth2/v2.0/token`
  - User: `https://graph.microsoft.com/v1.0/me` (see `../microsoft-graph-calendar/SOURCE.md`)

## What we use

Web app authorization code flow with `response_mode=query`, `prompt=consent`, a random one-time
`state`, PKCE `S256` (`code_challenge`, `code_challenge_method=S256`, then `code_verifier` on the
token call), and refresh with `offline_access`.

Scopes:
- Outlook Calendar: `Calendars.ReadWrite`, `offline_access`, `User.Read`.
  `Calendars.ReadWrite` is the least privileged delegated permission that can read and create/update/
  delete events; `offline_access` gives the refresh token; `User.Read` lets us read `/me`.
- Outlook email connector: `offline_access`, `User.Read`, `Mail.Read` (least privileged to read mail;
  `User.Read` for `/me`).

## Limits and error replies

- The redirect address must exactly match a Web redirect URI registered in the app registration
  (else `AADSTS50011` / `redirect_uri_mismatch`).
- Authorization code lifetime is about 1 minute; `code_verifier` must match the challenge.
- Refresh tokens: the token response returns a new `refresh_token` when `offline_access` was granted
  (initial and refresh). The client must replace the old one; we store it sealed.
- Token endpoint errors are JSON `{"error": "...", "error_description": "...", "error_codes": [...]}`.
  `invalid_grant` (for example AADSTS70000 / AADSTS700082) means the refresh token was revoked or
  expired: we clear the tokens and switch the connection off. 429/5xx are retried twice.
- A 401 from Graph with an expired access token triggers one forced refresh and retry; 403 means the
  permission was removed (tell the person to connect again).
- No webhooks are used. Nothing to do for a repeated webhook or a wrong signature.

## Comparison: our call -> doc -> right or wrong

| Our call | Doc address | Verdict |
| --- | --- | --- |
| `GET /{tenant}/oauth2/v2.0/authorize` with `client_id`, `response_type=code`, `redirect_uri`, `response_mode=query`, `scope`, `state`, `prompt=consent` | v2-oauth2-auth-code-flow, "Send the request" / parameter table | Right. Was wrong before repair: no PKCE. |
| `code_challenge` and `code_challenge_method=S256` on authorize; `code_verifier` on token | same doc, `code_challenge`, `code_challenge_method`, `code_verifier` ("recommended for all application types") | Added (was missing). Verifier kept in `calendar_oauth_states.code_verifier` with the state; S256 = base64url(sha256(verifier)). |
| `POST /{tenant}/oauth2/v2.0/token` form: `client_id`, `client_secret`, `code`, `redirect_uri`, `grant_type=authorization_code`, `scope`, `code_verifier` | same doc, "Redeem a code for an access token" parameter table | Right: `scope` is an optional Microsoft extension, `code_verifier` now sent, secret required for web apps. |
| Token reply `access_token`, `refresh_token`, `expires_in` | same doc, successful response | Right; `refresh_token` only comes with `offline_access` (we ask for it). |
| Refresh form: `client_id`, `client_secret`, `refresh_token`, `grant_type=refresh_token`, `scope` | same doc, "Refresh the access token" parameter table | Right: `scope` optional and equal to the original. New `refresh_token` replaces the old one (now stored; for Outlook already was). |
| `GET /v1.0/me` reply `mail` or `userPrincipalName` | Graph `user` resource; `User.Read` | Right. |
| Callback reads `state`, `code`, `error`; redirect address is `{base}/api/v1/calendar-integrations/outlook/callback` | same doc, authorization response and error response sections | Right. The address to paste into the app registration is shown on the settings page in the screens. |
