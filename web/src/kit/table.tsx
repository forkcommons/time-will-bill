// A list from the server: paging, sorting, search and filters (all kept in the address),
// choosing rows, columns to show or hide, export, and cards on a phone.
import { useEffect, useState, type ReactNode } from "react";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { Link, useSearchParams } from "react-router";
import { withParams, type Page, type Params } from "./api.ts";
import { ConfirmDelete, useToast } from "./overlay.tsx";
import { t, tn } from "./t.ts";
import { Button, cx, EmptyState, ErrorBox, Loading } from "./ui.tsx";

export interface Column<T> {
  /** Also the name the server sorts by. */
  id: string;
  label: string;
  render: (row: T) => ReactNode;
  sort?: boolean;
  /** Numbers and money stand at the end of the cell. */
  end?: boolean;
  /** Off until the person turns it on. */
  hidden?: boolean;
}

export interface Filter {
  name: string;
  label: string;
  options?: { value: string; label: string }[];
  type?: "date";
}

export interface BulkAction {
  label: string;
  run: (ids: (string | number)[]) => Promise<unknown>;
  /** Ask first; the text says what will be lost. */
  confirm?: string;
}

export interface TableProps<T> {
  /** Names the list: it is the start of the query key and keeps the column choice. */
  id: string;
  load: (params: Params) => Promise<Page<T>>;
  columns: Column<T>[];
  rowKey?: (row: T) => string | number;
  rowLink?: (row: T) => string;
  filters?: Filter[];
  search?: boolean;
  actions?: BulkAction[];
  /** Each gets the search, filters and sort of the list: { label: t("CSV"), path: "/api/v1/….csv" }. */
  exports?: { label: string; path: string }[];
  empty: { title: string; text: string; action?: ReactNode };
  perPage?: number;
}

function hiddenColumns<T>(id: string, columns: Column<T>[]): string[] {
  try {
    const saved = localStorage.getItem(`twb.columns.${id}`);
    if (saved) return JSON.parse(saved) as string[];
  } catch {
    // No storage: the defaults apply.
  }
  return columns.filter((c) => c.hidden).map((c) => c.id);
}

export function DataTable<T>({ id, load, columns, rowKey, rowLink, filters = [], search = true, actions, exports, empty, perPage = 25 }: TableProps<T>) {
  const key = rowKey ?? ((row: T) => (row as { id: number }).id);
  const [address, setAddress] = useSearchParams();
  const sort = address.get("sort") ?? "";
  const page = Number(address.get("page")) || 1;
  const size = Number(address.get("per_page")) || perPage;
  const query: Params = { q: address.get("q") ?? "", sort, ...Object.fromEntries(filters.map((f) => [f.name, address.get(f.name) ?? ""])) };
  const params: Params = { ...query, page, per_page: size };
  const result = useQuery({ queryKey: [id, "list", params], queryFn: () => load(params), placeholderData: keepPreviousData });

  const change = (changes: Record<string, string>) =>
    setAddress(
      (old) => {
        const next = new URLSearchParams(old);
        if (!("page" in changes)) next.delete("page");
        for (const [name, value] of Object.entries(changes)) {
          if (value) next.set(name, value);
          else next.delete(name);
        }
        return next;
      },
      { replace: true },
    );

  const [text, setText] = useState(String(query.q));
  // The address also changes by the back button.
  useEffect(() => setText(String(query.q)), [query.q]);
  useEffect(() => {
    if (text === query.q) return;
    const timer = setTimeout(() => change({ q: text }), 300);
    return () => clearTimeout(timer);
    // only typing starts the timer
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [text]);

  const [off, setOff] = useState(() => hiddenColumns(id, columns));
  const toggle = (column: string) => {
    const next = off.includes(column) ? off.filter((x) => x !== column) : [...off, column];
    setOff(next);
    localStorage.setItem(`twb.columns.${id}`, JSON.stringify(next));
  };
  const shown = columns.filter((c) => !off.includes(c.id));

  const [chosen, setChosen] = useState<(string | number)[]>([]);
  const [asking, setAsking] = useState<BulkAction | null>(null);
  const toast = useToast();
  const rows = result.data?.items ?? [];
  const total = result.data?.total ?? 0;
  const pages = Math.max(1, Math.ceil(total / size));
  const ids = rows.map(key);
  const picked = chosen.filter((x) => ids.includes(x));

  const run = async (action: BulkAction) => {
    await action.run(picked);
    setChosen([]);
    await result.refetch();
    toast(t("Done"));
  };
  const filtered = Object.values(query).some((v, i) => i !== 1 && v);

  return (
    <div className="datatable">
      <div className="row table-tools">
        {search && <input type="search" className="search" aria-label={t("Search")} placeholder={t("Search")} value={text} onChange={(e) => setText(e.target.value)} />}
        {filters.map((filter) => (
          <label key={filter.name} className="filter">
            <span>{filter.label}</span>
            {filter.type === "date" ? (
              <input type="date" value={String(query[filter.name])} onChange={(e) => change({ [filter.name]: e.target.value })} />
            ) : (
              <select value={String(query[filter.name])} onChange={(e) => change({ [filter.name]: e.target.value })}>
                <option value="">{t("All")}</option>
                {filter.options?.map((o) => <option key={o.value} value={o.value}>{o.label}</option>)}
              </select>
            )}
          </label>
        ))}
        <span className="grow" />
        <details className="columns">
          <summary className="btn quiet">{t("Columns")}</summary>
          <div className="menu-list">
            {columns.map((c) => (
              <label key={c.id} className="check">
                <input type="checkbox" checked={!off.includes(c.id)} onChange={() => toggle(c.id)} />
                <span>{c.label}</span>
              </label>
            ))}
          </div>
        </details>
        {exports?.map((e) => (
          <a key={e.path} className="btn quiet" href={withParams(e.path, query)} download>{e.label}</a>
        ))}
      </div>
      {actions && picked.length > 0 && (
        <div className="row bulk">
          <strong>{tn("{count} chosen", "{count} chosen", picked.length)}</strong>
          {actions.map((action) => (
            <Button key={action.label} small variant={action.confirm ? "danger" : "plain"} onClick={() => (action.confirm ? setAsking(action) : run(action).catch((e: Error) => toast(e.message, { tone: "bad" })))}>
              {action.label}
            </Button>
          ))}
        </div>
      )}
      <ErrorBox error={result.error} retry={() => void result.refetch()} />
      {result.isPending && <Loading />}
      {result.data && !rows.length && (
        filtered ? (
          <EmptyState title={t("Nothing matches")} text={t("Change the search or the filters.")}>
            <Button onClick={() => { setText(""); setAddress({}, { replace: true }); }}>{t("Show everything")}</Button>
          </EmptyState>
        ) : (
          <EmptyState title={empty.title} text={empty.text}>{empty.action}</EmptyState>
        )
      )}
      {rows.length > 0 && (
        <div className="table-wrap">
          <table className="cards">
            <thead>
              <tr>
                {actions && (
                  <th className="pick">
                    <input type="checkbox" aria-label={t("Choose all")} checked={picked.length === rows.length} onChange={(e) => setChosen(e.target.checked ? ids : [])} />
                  </th>
                )}
                {shown.map((c) => (
                  <th key={c.id} scope="col" className={cx(c.end && "end")} aria-sort={sort === c.id ? "ascending" : sort === `-${c.id}` ? "descending" : undefined}>
                    {c.sort ? (
                      <button type="button" className="sort" onClick={() => change({ sort: sort === c.id ? `-${c.id}` : c.id })}>
                        {c.label}
                        <span aria-hidden="true">{sort === c.id ? " ↑" : sort === `-${c.id}` ? " ↓" : ""}</span>
                      </button>
                    ) : (
                      c.label
                    )}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {rows.map((row) => (
                <tr key={key(row)}>
                  {actions && (
                    <td className="pick">
                      <input type="checkbox" aria-label={t("Choose this row")} checked={picked.includes(key(row))} onChange={(e) => setChosen(e.target.checked ? [...picked, key(row)] : picked.filter((x) => x !== key(row)))} />
                    </td>
                  )}
                  {shown.map((c, i) => (
                    <td key={c.id} data-label={c.label} className={cx(c.end && "end")}>
                      {i === 0 && rowLink ? <Link to={rowLink(row)}>{c.render(row)}</Link> : c.render(row)}
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
      {total > 0 && (
        <nav className="row between pager" aria-label={t("Pages")}>
          <span className="muted">{tn("{count} entry", "{count} entries", total)}</span>
          <span className="row">
            <Button small disabled={page <= 1} onClick={() => change({ page: String(page - 1) })}>{t("Previous")}</Button>
            <span>{t("Page {page} of {pages}", { page, pages })}</span>
            <Button small disabled={page >= pages} onClick={() => change({ page: String(page + 1) })}>{t("Next")}</Button>
          </span>
          <label className="filter">
            <span>{t("Per page")}</span>
            <select value={size} onChange={(e) => change({ per_page: e.target.value })}>
              {[10, 25, 50, 100].map((n) => <option key={n} value={n}>{n}</option>)}
            </select>
          </label>
        </nav>
      )}
      <ConfirmDelete open={asking !== null} title={asking?.label ?? ""} label={asking?.label} lost={asking?.confirm ?? ""} onClose={() => setAsking(null)} onDelete={() => run(asking!)} />
    </div>
  );
}
