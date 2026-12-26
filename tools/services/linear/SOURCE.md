# Linear GraphQL API

- Read: 2026-12-26.
- Docs:
  - Working with the GraphQL API: `https://developers.linear.app/docs/graphql/working-with-the-graphql-api`

## API version and addresses

Linear GraphQL API `https://api.linear.app/graphql`. Authentication is a personal API key in the `Authorization` header (no Bearer prefix), as the old connector sent it.

## What we use

- Connection test query: `query { viewer { id name } }`; GraphQL errors in `errors` fail the call.
- Sync query: `issues(first: 100, after: $after)` with pageInfo and nodes `id identifier title url team { key name } state { name }`; paginates up to 20 pages and filters `linear_team_keys` when set.
- Issues map to tasks `identifier: title`; states done, completed, canceled and cancelled map to done, otherwise todo.

## Limits and error replies

HTTP 400/401/429/5xx and GraphQL `errors` are possible; the client caps pagination at 20 pages of 100 issues. Rate limits use leaky-bucket complexity points; backoff on 429.

## Where the docs leave a doubt

The API key header form is the old connector form; Linear docs also show `Authorization: Bearer <key>` for OAuth tokens. The old program stored the key as an access token with `auth_type=api_key` and sent it raw.
