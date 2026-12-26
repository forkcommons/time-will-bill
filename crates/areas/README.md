# How to write an area

The example is `goals` (screens: `web/src/areas/goals`, see web/README.md). Your folder: `crates/areas/<area>/` (`src/lib.rs`, `tests/`), `parity/<area>.csv`, and `crates/schema/migrations/<area>/` for a new SQL file (`0002_words.sql`; never edit one that exists). The server knows your crate already. `use twb_core::..` is all of the base.

## 1. Declare (`lib.rs`)
```rust
pub fn area() -> Area {
    Area::new("goals")
        .module("weekly_goals")                    // ids: core/src/module_data.rs; off = 403
        .routes(|r| {
            r.get("/api/v1/weekly-goals", Need::signed_in().token("read:users"), api::list)
                .delete("/api/v1/weekly-goals/{id}", Need::signed_in(), api::delete)
        })
        .settings(&[Setting::bool("ui_show_weekly_goals", true, "Show Weekly goals in the menu").person()])
        .events(&["weekly_goal.created"])
}
twb_core::export_types!("goals", store::Goal, api::GoalInput, twb_core::Page<store::Goal>);
```
Also: `.permission(Permission{..})`, `.price_keys(&[..])`, `.cost_keys(&[..])`, `.job(Job::daily("x.y", 2, 0, f))`, `.listen("invoice.*", f)`.
`Need`: `perm("..")`, `any(&[..])`, `admin()`, `public("why")`. API keys work only on routes with `.token(scope)`.
A settings screen reads and saves at one address: `.settings_page("goals", &["ui_show_weekly_goals"])` gives `GET`/`PUT /api/v1/settings/goals`; its `path` in `index.ts` is that address. All keys of a page are office settings, or all personal ones. The area that keeps two-step sign-in gives `.second_step(check)`.
The base already declares the settings `company_name timezone currency date_format time_format app_base_url disabled_module_ids mail_*`.

## 2. Doors (`api.rs`)
`Ctx` first; then `Path`, `Query`, `Json`, `Upload` from `twb_core` (their errors have the right shape).
```rust
pub async fn create(c: Ctx, Json(input): Json<GoalInput>) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let goal = c.write(move |tx| store::create(tx, &user, NewGoal { target_hours: input.target_hours, .. })).await?;   // one transaction
    Ok((StatusCode::CREATED, Json(json!({ "weekly_goal": goal }))))
}
```

## 3. Rules and data (`store.rs`)
`&Reader` reads, `&Tx` writes; both work as a `rusqlite::Connection`. Write your own tables only.
```rust
tx.execute("DELETE FROM weekly_time_goals WHERE id = ?1", [id])?;
tx.log(Change::deleted("weekly_goal", id, &old.week_label).before(&old))?;   // also created, updated
tx.event("weekly_goal.deleted", json!({"id": id, "user_id": user.id}))      // declared in area()
```
- **Scope**: the permission opens the door, `user.scope(r)?` says which rows: `.own("t.user_id")`, `.own_or_all(col, user.can("view_all_x"))`, `.clients("c.id")`, `.projects("p.id")`, `.allows_project(id)`. A row the person may not see is `Error::not_found`.
- **PDF**: only an area that makes one adds `twb-pdf = { path = "../../pdf" }` (slow to build).
- **Numbers**: `Dec4` with `add`, `sub`, `mul_round(price, decimals)`, `percent`, `percent_of`, `div_to`; `currency_decimals("JPY")`. No floats. Round where the old program rounds.
- **Rounding**: the rules are in MONEY.md.
- **Time**: `tx.now()`, `tx.today()` (office), `tx.today_for(&user)`, `Date`, `Instant`.
- **Lists** (see `goals::store::page`): `list(r, &user, &ListSpec{..}, &query, filter, map_row)`, reply `page.also_as("old_key")`; `?page&per_page&sort=-name&q`. Price columns go in `price_sort`. Never put a price in `search` or a filter for people without `see_prices`.
- **Hidden money**: keys in `price_keys` / `cost_keys` become `null` in your JSON replies; the screen type is then `number | null` in fact. Files: build a `table::Table`, mark columns `.price()` / `.cost()`, `table.download(&user, ExportFormat::Csv, "name", ',')`. Never put a price in a text (a log description, a mail to a member).
- **Other things**: `tx.mail(&Mail::to(..))`, `tx.seal`/`unseal`, `c.app.files().save("folder", name, &bytes, files::Rules::IMAGES).await`, `c.app.send(http::Request::post(url).json(&x)?)`, `tx.setting::<bool>("key")`.
- A **listener** may run twice and gives up after 5 failures: let it write what must be done into your own table and let a job do it.

Reply errors are `{error, code, fields}`; `Error::conflict("..").with("goal_id", 7)` adds a key. A change sent as `null` to remove a value needs `Option<Option<T>>` (see `goals::api::GoalChange`). Live screens get `{"event": name, "data": {"id": ..}}`, so put `id` into the event payload.

## 4. Test (`tests/<area>.rs`), through the real doors
```rust
let app = TestApp::new(vec![twb_goals::area()]).await;   // clock: Wed 2026-03-04T10:00Z, UTC, EUR
let (ann, bob) = (app.member().await, app.manager().await);
let id = new_goal(&ann, json!({"target_hours": 40})).await;
assert_eq!(bob.get(&format!("/api/v1/weekly-goals/{id}")).await.status, 404);
```
Also `app.admin()`, `.role("viewer")`, `.with_permissions(&[..])`, `.api_key(&ann, &["read:users"])`, `.anonymous()`, `app.write(..)`, `.events()`, `.mails()`, `.set_now(..)`, `.run_job(..)`, `.stand_in(router)`.
At least: the normal way, a wrong input, no permission, another person's row, hidden prices. Test names say the rule.

Run: `cargo test -p twb-<area> -j 6` (writes the TypeScript types and `index.ts` to `web/src/areas/<area>/types/`; never write them by hand, commit them), `cargo clippy -p twb-<area> --all-targets -j 6 -- -D warnings`, `cargo fmt`.

## 5. Parity file `parity/<area>.csv`: `id,where,note`
`where`: one or more pointers split by `;` — `route:GET /api/v1/..` `column:t.c` `screen:/path` `test:twb-<area>::name` `setting:key` `job:..` `event:..` `perm:..` `kit:Part` `merged:<id>` `none:reason`. Not built yet = leave the line out.
`python tools/check_parity.py --area <area>` must show no wrong pointer.
