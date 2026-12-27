# Microsoft Graph, Microsoft identity platform and Bot Framework

- Read: 2026-12-26.
- Docs:
  - List joined teams (Graph): `https://learn.microsoft.com/en-us/graph/api/user-list-joinedteams?view=graph-rest-1.0`
  - Microsoft identity platform authorization code flow: `https://learn.microsoft.com/en-us/azure/active-directory/develop/v2-oauth2-auth-code-flow`
  - Bot Framework authentication: `https://learn.microsoft.com/en-us/azure/bot-service/rest-api/bot-framework-rest-connector-authentication?view=azure-bot-service-4.0`

## API version and addresses

Microsoft Graph v1.0 (`https://graph.microsoft.com/v1.0`), Microsoft identity platform v2.0 (`https://login.microsoftonline.com/{tenant}/oauth2/v2.0/authorize|token`), Bot Framework activity replies, Bot Framework OpenID metadata `https://login.botframework.com/v1/.well-known/openidconfiguration` and its `jwks_uri` `https://login.botframework.com/v1/.well-known/keys`.

## What we use

- Authorize scopes `ChannelMessage.Send Chat.ReadWrite offline_access User.Read`; tenant from `microsoft_teams_tenant_id` or `common`; exchange and refresh with form body; `/me` fills user info and tests the connection.
- `GET /v1.0/me/joinedTeams` for sync; `POST /v1.0/teams/{team}/channels/{channel}/messages` for a channel message.
- The bot route receives Bot Framework activities at `/api/integrations/teams/bot/messages`: it checks every call before doing anything else. The bearer token must be a JWT with header `alg: RS256` and a `kid`; the key is taken from the OpenID key document fetched through `core::http`. Keys are cached for 24 hours, and fetched again when a token names a key id that is not in the cache. The checks are: signature with that RSA key, issuer `https://api.botframework.com`, audience equal to the Microsoft Teams app id (office setting `microsoft_teams_client_id`), `exp`/`nbf` with a five-minute clock skew, and the token `serviceUrl` claim equal to the activity root `serviceUrl`. A request that fails any check, or when the app id is not configured, or when the key document cannot be read, is refused with 401. Message activities then get conversation rate limit 20 per minute and commands start, stop, status, today after removing `<at>` mentions and a leading `/tt`; replies are `{type: message, text, attachments: [AdaptiveCard]}`.

## Limits and error replies

401 renews the OAuth token once; 403 missing consent; 404 missing team; 429 with Retry-After; 5xx retry. Bot Framework key documents may be cached but must be refreshed at least once a day; we also refresh on an unknown `kid`. Bad or unverifiable bot tokens get 401 `{"type":"message","text":"Unauthorized"}`. Activities that are not messages get 200 `{}`.

## Where the docs leave a doubt

The docs mention optional channel `endorsements` on keys; the brief lists signature, issuer, audience, service address and time, so endorsements are not checked. The Bot Framework Emulator has a second signing path (MSA keys); it is not accepted here. The app id is read from the office setting `microsoft_teams_client_id` only.
