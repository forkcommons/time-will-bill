# Google OAuth 2.0 (web server apps)

- Read: 2026-12-26.
- Docs:
  - `https://developers.google.com/identity/protocols/oauth2/web-server` (Web server applications, OAuth 2.0).
  - `https://developers.google.com/identity/protocols/oauth2/scopes` and `https://developers.google.com/calendar/api/auth` (scope list and descriptions).
  - `https://developers.google.com/identity/openid-connect/openid-connect` (OpenID Connect discovery, `userinfo_endpoint`).
  - `https://developers.google.com/identity/protocols/oauth2/native-app` (read to check PKCE; only the installed/native app flow lists `code_challenge`).
- Endpoints used:
  - Authorize: `https://accounts.google.com/o/oauth2/v2/auth`
  - Token: `https://oauth2.googleapis.com/token`
  - Revoke: `https://oauth2.googleapis.com/revoke`
  - Userinfo: `https://openidconnect.googleapis.com/v1/userinfo`

## What we use

Authorization code flow for a confidential web app with `access_type=offline` (refresh token),
`prompt=consent`, `include_granted_scopes=true`, a random one-time `state` kept in
`calendar_oauth_states` for 10 minutes, and the token exchange, refresh and revoke calls.

Scopes kept to the smallest that do what the program does:
- `https://www.googleapis.com/auth/calendar.events` — view and edit events on all calendars.
- `https://www.googleapis.com/auth/calendar.calendarlist.readonly` — see the calendar list to pick one.
- `openid` and `email` — read the account e-mail from the userinfo endpoint.

The old connector asked for `calendar.readonly` (download any calendar) in addition; it was wider
than needed and does not replace `calendarlist.readonly` for the list.

PKCE: the Web server applications page does not document `code_challenge`/`code_verifier`; PKCE is
documented on the installed/native app page. Following "PKCE where the docs support it", the Google
web server flow has no PKCE. (Microsoft's authorization code flow documents and recommends it; see
`../microsoft-oauth/SOURCE.md`.)

## Limits and error replies

- Authorization codes are short lived (about 1 minute); the redirect address must exactly match one
  registered in the Google Cloud console for the client id (else `redirect_uri_mismatch`).
- Authorization errors come back on the redirect as `?error=access_denied` (or `invalid_request`,
  `redirect_uri_mismatch`).
- Token endpoint errors are JSON `{"error": "...", "error_description": "..."}`; `invalid_grant`
  means the code/refresh token is unusable or the user revoked access. We then clear the tokens and
  switch the connection off. 429/5xx are retried twice.
- Revoke: POST with the token as `token` parameter (we put it in the query and set
  `content-type: application/x-www-form-urlencoded`); 200 on success, 400 on error.
- Refresh response may include a new `refresh_token`. The client must discard the old one when a new
  one arrives; we store the replaced token.
- A 401 from a Google API call means the access token must be renewed; we renew once and retry.

## Comparison: our call -> doc -> right or wrong

| Our call | Doc address | Verdict |
| --- | --- | --- |
| `GET /o/oauth2/v2/auth` with `client_id`, `redirect_uri`, `response_type=code`, `scope`, `access_type=offline`, `include_granted_scopes=true`, `prompt=consent`, `state` | web-server page, "Step 2: Redirect to Google's OAuth 2.0 server", parameter table | Right shape. Scopes were too wide: `calendar.readonly` replaced by `calendar.calendarlist.readonly` (wrong before repair). No PKCE (not documented for web server apps). |
| Callback checks `state` and `error`, reads `code` | web-server page, "Step 4: Handle the OAuth 2.0 server response" | Right: one-time state from the database, error redirects back to the screen. |
| `POST https://oauth2.googleapis.com/token` form: `client_id`, `client_secret`, `code`, `grant_type=authorization_code`, `redirect_uri` | web-server page, "Step 5: Exchange authorization code for refresh and access tokens", HTTP/REST fields | Right; redirect address is the same as in the authorize URL. |
| Token reply `access_token`, `refresh_token`, `expires_in` | same page, response fields | Right. `expires_in` is reduced by 60 seconds for renewal. |
| `POST https://oauth2.googleapis.com/token` form: `client_id`, `client_secret`, `grant_type=refresh_token`, `refresh_token` | web-server page, "Refreshing an access token" / response fields | Right. Was wrong before repair: a returned `refresh_token` was ignored; now stored sealed (replaced token). `invalid_grant` now clears the connection and says to connect again. |
| `POST https://oauth2.googleapis.com/revoke?token=...` | web-server page, "Revoking a token" | Right (token parameter, form content type). |
| `GET https://openidconnect.googleapis.com/v1/userinfo` with `Authorization: Bearer` and reply `email` | OpenID Connect page (discovery `userinfo_endpoint`) | Right. |
