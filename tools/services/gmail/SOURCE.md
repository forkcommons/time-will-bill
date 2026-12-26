# Gmail API and Google OAuth 2.0

- Read: 2026-12-26.
- Docs:
  - users.threads.list: `https://developers.google.com/workspace/gmail/api/reference/rest/v1/users.threads/list`
  - users.threads.get: `https://developers.google.com/workspace/gmail/api/reference/rest/v1/users.threads/get`
  - users.getProfile: `https://developers.google.com/workspace/gmail/api/reference/rest/v1/users/getProfile`

## API version and addresses

Gmail API v1 (`https://gmail.googleapis.com/gmail/v1`), Google OAuth 2.0 (`https://accounts.google.com/o/oauth2/v2/auth`, `https://oauth2.googleapis.com/token`). The OAuth protocol details are in `../google-oauth/SOURCE.md`.

## What we use

- Authorize scopes `https://www.googleapis.com/auth/gmail.readonly` and `https://www.googleapis.com/auth/userinfo.email` with `access_type=offline`, `prompt=consent`; exchange and refresh with form body.
- `GET /gmail/v1/users/me/profile` for the connection test.
- `GET /gmail/v1/users/me/threads?maxResults=25` and `GET /gmail/v1/users/me/threads/{id}?format=metadata&metadataHeaders=From&metadataHeaders=To&metadataHeaders=Subject&metadataHeaders=Date` to list recent threads; messages are stored once by external message id and matched to CRM clients, contacts, open deals and leads.

## Limits and error replies

401 renews once; 403 missing scope or disabled API; 404 unknown thread; 429 and 5xx retry with backoff. `maxResults` is capped by Gmail; the code asks for 25.

## Where the docs leave a doubt

The old connector asked for `gmail.readonly`; the smallest set the old program needs is kept so behaviour stays the same. Thread details use `format=metadata` so message bodies are not downloaded.
