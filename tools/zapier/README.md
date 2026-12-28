# Zapier app definition

This folder holds the Zapier Platform CLI definition for Time Will Bill: four REST hook triggers
(new bill, bill paid, new client, new hours) and three actions (create hours, create client,
create task). The server doors it calls live in `crates/areas/links/src/zapier.rs`.

## Testing (Synthetic Only)

Time Will Bill does not maintain a live Zapier developer account or marketplace listing.
The Zapier triggers, REST hooks, polling endpoints, choices, actions, and role-based price
filtering are tested against a synthetic stand-in built from Zapier's documented REST hook
contract (see `tools/services/zapier/`):

```bash
cargo test -p twb-links zapier
```

If you want to run this definition against your own Zapier account later, sign in with
`zapier-platform login` and run `zapier-platform register` to create your own `.zapierapprc`.

## Required API Key Scopes

The API key needs `read:invoices`, `read:clients`, `write:clients`, `read:projects`,
`read:time_entries`, `write:time_entries`, `read:tasks`, and `write:tasks` (the hook and test
doors also ask for `read:clients`). Prices in replies are shown only to a key owner with
`see_prices`.
