// Pieces that the screens of this area share.
import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useParams } from "react-router";
import { api, Button, ConfirmDelete, DataTable, DateText, Dialog, Form, Money, t, useMe, useToast, type Field, type Option, type Values } from "../../kit";
import type { ProjectDetail } from "../projects/types/index.ts";
import type { Line, PriceList, Repriced } from "./types/index.ts";

export function useProject() {
  const { id = "" } = useParams();
  return useQuery({
    queryKey: ["projects", "one", id],
    queryFn: () => api.get<ProjectDetail>(`/api/v1/projects/${encodeURIComponent(id)}`),
  });
}

export function usePeople() {
  return useQuery({
    queryKey: ["projects", "people"],
    queryFn: () => api.get<{ people: { id: number; username: string; name: string }[] }>("/api/v1/projects/people"),
  });
}

export const listsApi = "/api/v1/price-lists";

export const people = (list: { id: number; name: string }[]): Option[] => list.map((p) => ({ value: p.id, label: p.name }));
export const codes = (list: string[]): Option[] => list.map((c) => ({ value: c, label: c }));
/** An id chosen in a form comes back as text. */
export const id = (value: unknown) => (value === null || value === undefined || value === "" ? null : Number(value));

export function repricedText(r: Repriced) {
  return t("{changed} hours entries get a new price. {billed} are on a bill and stay.", { changed: r.changed, billed: r.skipped_billed });
}

const priceFields = (list: PriceList, everybody: boolean, isNew: boolean): Field[] => [
  ...(isNew
    ? [{ name: "user_id", label: t("Person"), type: "choice", required: !everybody, options: people(list.people), help: everybody ? t("Leave empty for everybody") : undefined } as Field]
    : []),
  { name: "hourly_rate", label: t("Price per hour"), type: "money", required: true, currency: list.currency_code },
  { name: "effective_from", label: t("Valid from"), type: "date", help: t("Leave empty for no start") },
  { name: "effective_to", label: t("Valid until"), type: "date", help: t("Leave empty for no end") },
  { name: "apply_from", label: t("Also reprice hours from"), type: "date", help: t("Leave empty to keep the price of hours already entered. Hours on a bill never change.") },
];

/** The lines of a price list, with add, change and delete. */
export function PriceLines({ list, url, lineUrl, everybody, queryKey }: { list: PriceList; url: string; lineUrl: string; everybody: boolean; queryKey: string }) {
  const client = useQueryClient();
  const toast = useToast();
  const seePrices = useMe().permissions.includes("see_prices");
  const [editing, setEditing] = useState<Line | "new" | null>(null);
  const [deleting, setDeleting] = useState<Line | null>(null);
  const refresh = () => client.invalidateQueries({ queryKey: [queryKey] });
  const who = (line: Line) => (line.user_id === null ? t("Everybody") : <span data-raw="">{line.user_display_name}</span>);

  const save = async (values: Values) => {
    // An empty date means "no limit", so it is sent as empty text.
    const body = { ...values, user_id: id(values.user_id), effective_from: values.effective_from ?? "", effective_to: values.effective_to ?? "" };
    const reply = editing === "new"
      ? await api.post<{ repriced: Repriced | null }>(url, body)
      : await api.put<{ repriced: Repriced | null }>(`${lineUrl}/${(editing as Line).id}`, body);
    await refresh();
    setEditing(null);
    toast(reply.repriced ? repricedText(reply.repriced) : t("Price saved"));
  };

  return (
    <>
      {seePrices && <div><Button variant="primary" onClick={() => setEditing("new")}>{t("Add price")}</Button></div>}
      <DataTable<Line>
        id={queryKey}
        search={false}
        load={async () => ({ items: list.lines, total: list.lines.length, page: 1, per_page: Math.max(1, list.lines.length) })}
        perPage={100}
        columns={[
          { id: "who", label: t("Person"), render: who },
          { id: "hourly_rate", label: t("Price per hour"), end: true, render: (l) => <Money value={l.hourly_rate} currency={list.currency_code} /> },
          { id: "from", label: t("Valid from"), render: (l) => <DateText value={l.effective_from} /> },
          { id: "to", label: t("Valid until"), render: (l) => <DateText value={l.effective_to} /> },
          ...(seePrices
            ? [{
                id: "actions",
                label: t("Actions"),
                end: true,
                render: (l: Line) => (
                  <span className="row">
                    <Button small onClick={() => setEditing(l)}>{t("Edit")}</Button>
                    <Button small variant="danger" onClick={() => setDeleting(l)}>{t("Delete")}</Button>
                  </span>
                ),
              }]
            : []),
        ]}
        empty={{ title: t("No prices yet"), text: t("Add a price to use it for new hours.") }}
      />
      {seePrices && (
        <>
          <Dialog title={editing === "new" ? t("Add price") : t("Change price")} open={editing !== null} onClose={() => setEditing(null)}>
            {editing !== null && (
              <Form noGuard fields={priceFields(list, everybody, editing === "new")} values={editing === "new" ? {} : { ...editing }} onCancel={() => setEditing(null)} onSubmit={save} />
            )}
          </Dialog>
          <ConfirmDelete
            open={deleting !== null}
            title={t("Delete price")}
            lost={t("This price line is deleted. Hours already entered keep their price.")}
            onClose={() => setDeleting(null)}
            onDelete={async () => {
              await api.del(`${lineUrl}/${deleting!.id}`);
              setDeleting(null);
              await refresh();
              toast(t("Price deleted"));
            }}
          />
        </>
      )}
    </>
  );
}
