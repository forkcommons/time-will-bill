# The screens of Time Will Bill

`npm run dev` (with the pretend program; `TWB_API=http://127.0.0.1:port npm run dev` for a real one) ·
`npm run check -- <area>` · `npm run build` · `npm run walk` · `npm run texts`. `/kit` shows every part, light and dark.

## A new area
Make `src/areas/<area>/`. Nothing else changes: the folder is found by itself. Copy `src/areas/goals`.

| File | What it holds |
|---|---|
| `index.ts` | `routes`, `menu`, `commands`, and if needed `widgets`, `settingsPages`, `search` |
| `*.tsx` | the screens (`export default`) |
| `types/` | the types of the API, written by ts-rs from the crate of the area |
| `mock.ts` | the doors of the area for `dev`, the walk and tests: `export function mock(): MockRoute[]` |
| `walk.ts` | if a `sample` address needs a row in a real program: `export async function seed(post)` |

`mock.ts` also runs in plain Node: imports need `.ts` endings; no JSX, no `import.meta`.
Every page needs a main heading (`PageHead`), and every route with `:id` a `sample` address: the walk checks both.

`index.ts` is in the first page: keep it small. Import only `kit/t` and `kit/area` in it; screens and widgets with `import()`.

```ts
export const routes: Area["routes"] = [
  { path: "/goals", module, load: () => import("./List.tsx") },
  { path: "/goals/:id", module, sample: "/goals/1", load: () => import("./Detail.tsx") }, // sample: for the walk
];
export const menu: Area["menu"] = [{ id: "weekly_goals", group: "time", label: msg("Weekly Goals"), to: "/goals", module }];
export const commands: Area["commands"] = [{ id: "goals.new", label: msg("New Goal"), keys: "c g", to: "/goals/new", module }];
```
`permission` is a name, a list (one is enough) or `"admin"`; `module` hides it when the module is off. Menu ids, their order and the phone bar: `kit/menu.ts`.
A command goes somewhere (`to`) or does something (`run: () => …`).

## A list
```tsx
<DataTable<Goal>
  id="goals"                                        // start of the query key; invalidate ["goals"] after a change
  load={(params) => api.get<Page<Goal>>(goalsApi, params)}   // gets q, sort ("-name"), page, per_page, filters
  filters={[{ name: "status", label: t("Status"), options: statuses() }]}
  rowLink={(goal) => `/goals/${goal.id}`}
  columns={[{ id: "target_hours", label: t("Target"), sort: true, end: true, render: (g) => <Hours hours={g.target_hours} /> }]}
  empty={{ title: t("No goals yet"), text: t("Create a weekly time goal to start tracking your progress") }}
/>
```

## A form
```tsx
<Form
  fields={[{ name: "target_hours", label: t("Target Hours"), type: "hours", required: true }, ...commonFields()]}
  values={{ ...goal }}                 // as the program sends them
  onSubmit={async (values) => {        // numbers and money come as text, hours as "1.5" (or seconds)
    await api.put(`${goalsApi}/${goal.id}`, values);
    await client.invalidateQueries({ queryKey: ["goals"] });
    toast(t("Weekly time goal updated successfully!"));
    await navigate(`/goals/${goal.id}`);
  }}
/>
```
An error of the program with `fields` appears at those fields; leaving with changes asks first. With a file in the form, send `toFormData(values)`.

## Rules
- Everything from `../../kit`. No own buttons, tables, dialogs or colours; layout with `Stack`, `Row`, `Grid`, `Card`.
- Every text in `t("…")`, plural `tn("{count} entry", "{count} entries", n)`, outside a component `msg("…")`.
  Never build a sentence from pieces. Text from the database goes in `<Data>` or `data-raw`.
- Money `<Money>`, durations `<Hours>`, dates `<DateText>`. Never format them yourself and never add up money.
- A delete uses `ConfirmDelete` and says what will be lost. An empty list says what to do next.
- Live: `useLive("weekly_goal.", () => void query.refetch())`.
