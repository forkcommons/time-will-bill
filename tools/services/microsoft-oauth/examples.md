# Made-up examples (Microsoft identity platform v2.0 shapes)

## Authorization request with PKCE

```http
GET /common/oauth2/v2.0/authorize?client_id=00000000-0000-0000-0000-000000000001&response_type=code&redirect_uri=https%3A%2F%2Foffice.example.test%2Fapi%2Fv1%2Fcalendar-integrations%2Foutlook%2Fcallback&response_mode=query&scope=Calendars.ReadWrite%20offline_access%20User.Read&state=example-state-value&prompt=consent&code_challenge=example-challenge-base64url&code_challenge_method=S256 HTTP/1.1
Host: login.microsoftonline.com
```

Redirect back:
```http
GET /api/v1/calendar-integrations/outlook/callback?code=example-code&state=example-state-value HTTP/1.1
Host: office.example.test
```

## Token exchange

```http
POST /common/oauth2/v2.0/token HTTP/1.1
Host: login.microsoftonline.com
Content-Type: application/x-www-form-urlencoded

client_id=00000000-0000-0000-0000-000000000001&client_secret=example-secret&code=example-code&redirect_uri=https%3A%2F%2Foffice.example.test%2Fapi%2Fv1%2Fcalendar-integrations%2Foutlook%2Fcallback&grant_type=authorization_code&scope=Calendars.ReadWrite%20offline_access%20User.Read&code_verifier=example-verifier-43-characters-minimum-here
```

Reply (200):
```json
{
  "token_type": "Bearer",
  "scope": "Calendars.ReadWrite offline_access User.Read",
  "expires_in": 3599,
  "access_token": "example-access-1",
  "refresh_token": "example-refresh-1"
}
```

## Refresh with a replaced refresh token

Request:
```http
POST /common/oauth2/v2.0/token HTTP/1.1
Host: login.microsoftonline.com
Content-Type: application/x-www-form-urlencoded

client_id=00000000-0000-0000-0000-000000000001&client_secret=example-secret&refresh_token=example-refresh-1&grant_type=refresh_token&scope=Calendars.ReadWrite%20offline_access%20User.Read
```

Reply (200):
```json
{
  "token_type": "Bearer",
  "scope": "Calendars.ReadWrite offline_access User.Read",
  "expires_in": 3599,
  "access_token": "example-access-2",
  "refresh_token": "example-refresh-2"
}
```

## Revoked permission (400)

```json
{
  "error": "invalid_grant",
  "error_description": "AADSTS700082: The refresh token has expired due to inactivity. Trace ID: ...",
  "error_codes": [700082],
  "timestamp": "2026-12-26 10:00:00Z",
  "trace_id": "example-trace",
  "correlation_id": "example-correlation"
}
```

## User

```http
GET /v1.0/me HTTP/1.1
Host: graph.microsoft.com
Authorization: Bearer example-access-1
```

Reply (200):
```json
{"id": "00000000-0000-0000-0000-000000000002", "mail": "person@example.test", "userPrincipalName": "person@example.test"}
```
