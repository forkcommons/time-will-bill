# Made-up examples (Google OAuth 2.0 web server flow shapes)

## Authorization request

```http
GET /o/oauth2/v2/auth?client_id=example-client-id&redirect_uri=https%3A%2F%2Foffice.example.test%2Fapi%2Fv1%2Fcalendar-integrations%2Fgoogle%2Fcallback&response_type=code&scope=https%3A%2F%2Fwww.googleapis.com%2Fauth%2Fcalendar.events%20https%3A%2F%2Fwww.googleapis.com%2Fauth%2Fcalendar.calendarlist.readonly%20openid%20email&access_type=offline&include_granted_scopes=true&prompt=consent&state=example-state-value HTTP/1.1
Host: accounts.google.com
```

Redirect back (error):
```http
GET /api/v1/calendar-integrations/google/callback?error=access_denied HTTP/1.1
Host: office.example.test
```

## Token exchange

```http
POST /token HTTP/1.1
Host: oauth2.googleapis.com
Content-Type: application/x-www-form-urlencoded

client_id=example-client-id&client_secret=example-secret&code=example-code&grant_type=authorization_code&redirect_uri=https%3A%2F%2Foffice.example.test%2Fapi%2Fv1%2Fcalendar-integrations%2Fgoogle%2Fcallback
```

Reply (200):
```json
{
  "access_token": "example-access-1",
  "expires_in": 3599,
  "refresh_token": "example-refresh-1",
  "scope": "https://www.googleapis.com/auth/calendar.events https://www.googleapis.com/auth/calendar.calendarlist.readonly openid email",
  "token_type": "Bearer"
}
```

## Refresh (with a replaced refresh token)

Request:
```http
POST /token HTTP/1.1
Host: oauth2.googleapis.com
Content-Type: application/x-www-form-urlencoded

client_id=example-client-id&client_secret=example-secret&grant_type=refresh_token&refresh_token=example-refresh-1
```

Reply (200):
```json
{
  "access_token": "example-access-2",
  "expires_in": 3600,
  "refresh_token": "example-refresh-2",
  "scope": "https://www.googleapis.com/auth/calendar.events https://www.googleapis.com/auth/calendar.calendarlist.readonly openid email",
  "token_type": "Bearer"
}
```

Revoked grant (400):
```json
{"error": "invalid_grant", "error_description": "Token has been expired or revoked."}
```

## Userinfo

```http
GET /v1/userinfo HTTP/1.1
Host: openidconnect.googleapis.com
Authorization: Bearer example-access-1
```

Reply (200):
```json
{"sub": "100000000000000000001", "email": "person@example.test", "email_verified": true}
```

## Revoke

```http
POST /revoke?token=example-refresh-2 HTTP/1.1
Host: oauth2.googleapis.com
Content-Type: application/x-www-form-urlencoded
```

Reply (200): empty body. Error is 400 with `{"error":"invalid_token","error_description":"..."}`.
