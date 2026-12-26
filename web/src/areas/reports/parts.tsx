// Shared parts of the reports screens: the choices in the address, the filters, the saved views,
// the export links and a table that folds to cards on a phone.
import { useState, type ReactNode } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useSearchParams } from "react-router";
import {
  api,
  Badge,
  Button,
  Card,
  ConfirmDelete,
  Data,
  ErrorBox,
  Form,
  Loading,
  Row,
  Stack,
  t,
  useToast,
  type Field,
  type Values,
} from "../../kit";
import type { ReportOptions, SavedView } from "./types/index.ts";

export const REPORTS_API = "/api/v1/reports";

export function useOptions() {
  return useQuery({
    queryKey: ["reports", "options"],
    queryFn: () => api.get<ReportOptions>(`${REPORTS_API}/options`),
  });
}

/** Filters kept in the address, so that every report can be linked and reloaded. */
export function useAddressFilters(keys: string[]) {
  const [address, setAddress] = useSearchParams();
  const params: Record<string, string> = {};
  for (const key of keys) {
    const value = address.get(key);
    if (value) params[key] = value;
  }
  const query = new URLSearchParams(params).toString();
  const setFilters = (filters: Record<string, unknown>) => {
    const next = new URLSearchParams();
    for (const key of keys) {
      const value = filters[key];
      if (value !== undefined && value !== null && String(value).trim() !== "") next.set(key, String(value));
    }
    setAddress(next, { replace: true });
  };
  return { params, query, setFilters };
}

export function choiceOptions(items: { id: number; name: string }[]) {
  return items.map((item) => ({ value: String(item.id), label: item.name }));
}

export function dateFields(options?: ReportOptions): Field[] {
  return [
    { name: "start_date", label: t("Start Date"), type: "date", help: options ? t("Default: last 30 days") : undefined },
    { name: "end_date", label: t("End Date"), type: "date" },
  ];
}

export function FilterCard({
  title,
  fields,
  params,
  defaults,
  onApply,
  children,
}: {
  title?: string;
  fields: Field[];
  params: Record<string, string>;
  defaults?: Record<string, string>;
  onApply: (values: Values) => void;
  children?: ReactNode;
}) {
  return (
    <Card title={title ?? t("Filters")}>
      <Stack>
        <Form
          key={JSON.stringify(params) + String(fields.length)}
          fields={fields}
          values={{ ...defaults, ...params }}
          submitLabel={t("Apply")}
          onSubmit={(values) => onApply(values)}
          noGuard
        />
        {children}
      </Stack>
    </Card>
  );
}

export function ExportLinks({ base, query }: { base: string; query: string }) {
  const suffix = query ? `?${query}` : "";
  return (
    <Row>
      <a className="btn quiet" href={`${base}.csv${suffix}`} download>{t("CSV")}</a>
      <a className="btn quiet" href={`${base}.xlsx${suffix}`} download>{t("Excel")}</a>
      <a className="btn quiet" href={`${base}.pdf${suffix}`} download>{t("PDF")}</a>
    </Row>
  );
}

/** Save the filters of a report as a view, apply a view, share it, or delete it. */
export function SavedViews({
  report,
  params,
  onApply,
}: {
  report: string;
  params: Record<string, string>;
  onApply: (filters: Record<string, string>) => void;
}) {
  const client = useQueryClient();
  const toast = useToast();
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const [share, setShare] = useState<{ name: string; url: string } | null>(null);
  const [deleting, setDeleting] = useState<SavedView | null>(null);
  const query = useQuery({
    queryKey: ["reports", "views", report],
    queryFn: () => api.get<{ views: SavedView[] }>(`${REPORTS_API}/views`, { report }),
  });
  const views = query.data?.views ?? [];
  const refresh = () => client.invalidateQueries({ queryKey: ["reports", "views", report] });
  const save = async () => {
    if (!name.trim()) {
      toast(t("Enter a name for the view."), { tone: "bad" });
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await api.post(`${REPORTS_API}/views`, { name, report, scope: "private", filters: params });
      setName("");
      await refresh();
      toast(t("View saved"));
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  };
  const makeLink = async (view: SavedView) => {
    setError(null);
    try {
      const reply = await api.post<{ url: string }>(`${REPORTS_API}/saved/${view.id}/share`, { expiry: "7d" });
      setShare({ name: view.name, url: reply.url });
      await refresh();
      toast(t("Share link created"));
    } catch (e) {
      setError(e);
    }
  };
  const copy = async () => {
    if (!share) return;
    try {
      await navigator.clipboard.writeText(share.url);
      toast(t("Link copied"));
    } catch {
      toast(t("Select the link and copy it."), { tone: "bad" });
    }
  };
  return (
    <Card title={t("Saved views")}>
      <Stack>
        <ErrorBox error={error ?? query.error} retry={() => void query.refetch()} />
        {query.isPending && <Loading />}
        <div className="row">
          <label className="filter">
            <span>{t("View name")}</span>
            <input value={name} onChange={(e) => setName(e.target.value)} maxLength={120} />
          </label>
          <Button variant="primary" onClick={() => void save()} disabled={busy}>{t("Save view")}</Button>
        </div>
        {views.length === 0 && !query.isPending && (
          <p className="muted">{t("No saved views for this report yet. Set the filters you like and save them as a view.")}</p>
        )}
        {views.length > 0 && (
          <div className="table-wrap">
            <table className="cards">
              <thead>
                <tr>
                  <th scope="col">{t("View")}</th>
                  <th scope="col">{t("Actions")}</th>
                </tr>
              </thead>
              <tbody>
                {views.map((view) => (
                  <tr key={view.id}>
                    <td data-label={t("View")}>
                      <Data>{view.name}</Data>{" "}
                      {view.scope !== "private" && <Badge tone="info">{t("Shared")}</Badge>}
                    </td>
                    <td data-label={t("Actions")}>
                      <Row>
                        <Button small onClick={() => onApply(view.filters)}>{t("Apply view")}</Button>
                        <Button small onClick={() => void makeLink(view)}>{t("Share")}</Button>
                        <Button small variant="danger" onClick={() => setDeleting(view)}>{t("Delete")}</Button>
                      </Row>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
        {share && (
          <div className="stack">
            <p>{t("Share link for {name} (7 days):", { name: share.name })}</p>
            <div className="row">
              <label className="filter grow">
                <span>{t("Link")}</span>
                <input readOnly value={share.url} onFocus={(e) => e.target.select()} />
              </label>
              <Button onClick={() => void copy()}>{t("Copy")}</Button>
              <Button variant="quiet" onClick={() => setShare(null)}>{t("Close")}</Button>
            </div>
          </div>
        )}
        <ConfirmDelete
          open={deleting !== null}
          title={t("Delete this saved view?")}
          lost={t("This removes the saved view. Share links made from it stop working.")}
          onClose={() => setDeleting(null)}
          onDelete={async () => {
            if (!deleting) return;
            await api.del(`${REPORTS_API}/views/${deleting.id}`);
            setDeleting(null);
            await refresh();
            toast(t("View deleted"));
          }}
        />
      </Stack>
    </Card>
  );
}
