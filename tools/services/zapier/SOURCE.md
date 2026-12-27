# Zapier REST hooks and Platform CLI

- Read: 2026-12-26.
- Docs:
  - REST hook trigger (CLI): `https://docs.zapier.com/integrations/build/cli-hook-trigger`
  - REST hook trigger (Platform UI): `https://docs.zapier.com/integrations/build/hook-trigger`
  - Dynamic dropdowns: `https://docs.zapier.com/integrations/build-cli/dynamic-dropdowns`
  - App definition schema: `https://github.com/zapier/zapier-platform/blob/main/packages/schema/docs/build/schema.md`

## API version and addresses

Zapier Platform CLI (`zapier-platform-core` v19, platform version 19.0.0 in the app definition).
Zapier calls our program at the address the office sets in `base_url`, under `/api/v1/zapier/`.

## What we use

- REST hook subscribe: `POST /api/v1/zapier/hooks` with JSON `{event, url}` where `url` is
  `bundle.targetUrl`; replies 201 with `{id, event, url, created_at}`; the id is kept in
  `bundle.subscribeData.id`.
- REST hook unsubscribe: `DELETE /api/v1/zapier/hooks/{id}`; replies 200 with the removed hook.
  Sending to a removed hook is our job to stop: the hook row is gone, so nothing is sent.
- Hook trigger `perform`: returns `[bundle.cleanedRequest]`; our listener posts one JSON object to
  the target URL, the same shape as the sample list.
- Sample list (`performList`): `GET /api/v1/zapier/triggers/{event}/sample`, a JSON array newest
  first with `id` on every row. Events: `new_bill`, `bill_paid`, `new_client`, `new_hours`.
- Polling doors: `GET /api/v1/zapier/triggers/{event}/poll?since_id=..&limit=..`, a JSON array
  newest first; `since_id` keeps rows with a larger id; `limit` is 1..100.
- Key test: `GET /api/v1/zapier/test` returns `{ok, success, user}` and needs `read:clients`.
- Drop-down names: `GET /api/v1/zapier/choices/clients|projects|tasks` returns
  `{results: [{id, label}], paging_token: null}` as the CLI choices function needs.
- Actions: `POST /api/v1/zapier/actions/time-entries`, `/clients`, `/tasks`; replies 201 with the
  new row (`id` on it). Scopes: `write:time_entries`, `write:clients`, `write:tasks`.
- Auth: API key as `Authorization: Bearer <token>`. Our core price filter hides price keys in every
  reply unless the key owner has `see_prices`.

## Limits and error replies

Zapier expects a 201 subscribe reply and a JSON array from the sample/polling doors. A hook that is
switched off stops the subscription; if one still arrives, Zapier answers 410. Our error replies
are the program's `{error, code, fields}` JSON: 400 wrong input, 401/403 key or scope, 404 row not
visible or unknown event, 409 conflict. Delivery to a target URL has a 10 second timeout and its
failure is logged; it does not block the save or the other hooks.

## Where the docs leave a doubt

The docs do not fix a payload shape for subscribe beyond `targetUrl` and an `id` in the reply; our
own app sends `{event, url}` and reads `id`. The polling doors are an extra on our side: the app
definition uses REST hooks. The app definition cannot be published here because there is no Zapier
account; `zapier-platform push` needs a login and `.zapierapprc`.
