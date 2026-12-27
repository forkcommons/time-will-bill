# Zapier app definition

This folder holds the Zapier Platform CLI definition for Time Will Bill: four REST hook triggers
(new bill, bill paid, new client, new hours) and three actions (create hours, create client,
create task). The server doors it calls live in `crates/areas/links/src/zapier.rs`.

It cannot be put online from this computer. Publishing needs a Zapier account, a login through
`zapier-platform login`, and an app id in `.zapierapprc` made by `zapier-platform register`.
Without those steps it stays a local definition only.

The API key needs the scopes `read:invoices`, `read:clients`, `write:clients`,
`read:time_entries`, `write:time_entries`, `read:tasks` and `write:tasks` (the hook and test doors
also ask for `read:clients`). Prices in replies are shown only to a key owner with `see_prices`.
