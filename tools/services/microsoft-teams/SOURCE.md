# Microsoft Graph, Microsoft identity platform and Bot Framework

- Read: 2026-12-26.
- Docs:
  - List joined teams (Graph): `https://learn.microsoft.com/en-us/graph/api/user-list-joinedteams?view=graph-rest-1.0`
  - Microsoft identity platform authorization code flow: `https://learn.microsoft.com/en-us/azure/active-directory/develop/v2-oauth2-auth-code-flow`
  - Bot Framework authentication: `https://learn.microsoft.com/en-us/azure/bot-service/rest-api/bot-framework-rest-connector-authentication?view=azure-bot-service-4.0`

## API version and addresses

Microsoft Graph v1.0 (`https://graph.microsoft.com/v1.0`), Microsoft identity platform v2.0 (`https://login.microsoftonline.com/{tenant}/oauth2/v2.0/authorize|token`), Bot Framework activity replies.

## What we use

- Authorize scopes `ChannelMessage.Send Chat.ReadWrite offline_access User.Read`; tenant from `microsoft_teams_tenant_id` or `common`; exchange and refresh with form body; `/me` fills user info and tests the connection.
- `GET /v1.0/me/joinedTeams` for sync; `POST /v1.0/teams/{team}/channels/{channel}/messages` for a channel message.
- The bot route receives Bot Framework activities at `/api/integrations/teams/bot/messages`: message activities only, conversation rate limit 20 per minute, text commands start, stop, status, today after removing `<at>` mentions and a leading `/tt`. Replies are `{type: message, text, attachments: [AdaptiveCard]}`.

## Limits and error replies

401 renews the token once; 403 missing consent; 404 missing team; 429 with Retry-After; 5xx retry. Bot Framework requires a valid bearer JWT; the old program fell back to a presence check when its JWT library or key set was unavailable, and this build keeps that fallback (documented as a doubt below).

## Where the docs leave a doubt

Full RS256 validation of Bot Framework JWTs against `https://login.botframework.com/v1/.well-known/keys.json` was not built; only a non-empty Bearer token is required (the old Python code had the same soft fallback when its JWT client was missing). This is listed in the report as NOT DONE for full verification.
