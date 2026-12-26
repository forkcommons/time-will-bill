# Trello REST API and token authorization

- Read: 2026-12-26.
- Docs:
  - Trello REST API: `https://developer.atlassian.com/cloud/trello/rest/`

## API version and addresses

Trello REST API `https://api.trello.com/1`. Authorization is the Trello token flow: `https://trello.com/1/OAuthAuthorizeToken` returns a token directly; API key and secret are set by an administrator.

## What we use

- Authorize URL: `key`, `name=Time Will Bill Integration`, `response_type=token`, `scope=read,write`, `expiration=never`, `redirect_uri`. The callback code is the token.
- All API calls send `key` and `token` as query parameters.
- `GET /members/me` for the connection test; `GET /members/me/boards?filter=open`, `GET /boards/{id}/cards?filter=open`, `GET /lists/{id}` for import.
- `POST /boards/{id}/cards` and `PUT /cards/{id}` send `name`, `desc`, `idList` (JSON body) for export.

## Limits and error replies

Errors are HTTP 400/401/404 with a short text message. Trello tokens do not expire. Rate limits are per key/token; 429 retries later.

## Where the docs leave a doubt

Trello uses `key` and `token` query parameters on every call; a header is also accepted by Trello but not used here. The old sync direction names are `trello_to_timetracker`, `timetracker_to_trello` and `bidirectional`.
