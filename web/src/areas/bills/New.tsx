import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useNavigate, useSearchParams } from "react-router";
import {
  api, ApiError, Button, Card, DateText, Form, Hours, Loading, Money, PageHead, Stack, t, useToast,
  type Field, type Option, type Page, type Values,
} from "../../kit";
import { invoicesApi, layouts, lineTemplates } from "./parts.tsx";
import type { FormContext } from "./context.ts";
import type { WorkOptions } from "./types/index.ts";

interface Choice {
  key: string;
  id: number;
  label: string;
  detail: React.ReactNode;
  value: React.ReactNode;
}

const kinds = ["time_entry_ids", "cost_ids", "fee_ids", "expense_ids", "good_ids"] as const;

/** The work that could go on the bill, everything ticked at first. */
function choices(work: WorkOptions): Record<(typeof kinds)[number], Choice[]> {
  return {
    time_entry_ids: work.entries.map((e) => ({ key: `t${e.id}`, id: e.id, label: e.notes || e.task || e.project || e.person, detail: <><DateText value={e.date} /> · <span data-raw="">{e.person}</span></>, value: <Hours seconds={e.duration_seconds} /> })),
    cost_ids: work.costs.map((c) => ({ key: `c${c.id}`, id: c.id, label: c.description, detail: <DateText value={c.cost_date} />, value: <Money value={c.amount} currency={c.currency_code} /> })),
    fee_ids: work.fees.map((f) => ({ key: `f${f.id}`, id: f.id, label: f.name, detail: <DateText value={f.fee_date} />, value: <Money value={f.amount} /> })),
    expense_ids: work.expenses.map((x) => ({ key: `x${x.id}`, id: x.id, label: x.title, detail: <DateText value={x.expense_date} />, value: <Money value={x.amount} currency={x.currency_code} /> })),
    good_ids: work.goods.map((g) => ({ key: `g${g.id}`, id: g.id, label: g.name, detail: null, value: <Money value={g.total_amount} currency={g.currency_code} /> })),
  };
}

export default function NewInvoice() {
  const [address] = useSearchParams();
  const navigate = useNavigate();
  const toast = useToast();
  const [values, setValues] = useState<Values>({ bill_work: true, client_id: null, project_ids: [], from: "", to: "" });
  const [left, setLeft] = useState<Set<string>>(new Set());
  // A typed number another bill has: what the server says, and how to send it again with the next free one.
  const [taken, setTaken] = useState<{
    text: string;
    nextFree: string;
    path: string;
    body: Record<string, unknown>;
  } | null>(null);
  const client = values.client_id as Option | number | null;
  const chosen = client && typeof client === "object" ? Number(client.value) : Number(client);
  const clientId = chosen || Number(address.get("client_id")) || 0;
  const projectIds = ((values.project_ids as (string | number)[] | undefined) ?? []).map(Number);

  const context = useQuery({
    queryKey: ["invoices", "form", clientId],
    queryFn: () => api.get<FormContext>(`${invoicesApi}/form-context`, { client_id: clientId || null }),
  });
  const work = useQuery({
    queryKey: ["invoices", "work", clientId, projectIds.join(), values.from, values.to],
    queryFn: () => api.get<WorkOptions>(`${invoicesApi}/work-options`, { client_id: clientId, project_ids: projectIds.join(), from: String(values.from ?? ""), to: String(values.to ?? "") }),
    enabled: clientId > 0 && Boolean(values.bill_work),
  });
  // A client named in the address shows in the Client box from the start.
  const asked = Number(address.get("client_id")) || 0;
  const preset = useQuery({
    queryKey: ["invoices", "preset-client", asked],
    queryFn: () => api.get<{ client: { id: number; name: string } }>(`/api/v1/clients/${asked}`),
    enabled: asked > 0,
    retry: false,
  });
  const series = Number(values.billing_entity_id) || 0;
  const number = useQuery({
    queryKey: ["invoices", "number", series, clientId, values.client_entity_id, values.issue_date],
    queryFn: () => api.get<{ series: string | false; number?: string; printed?: string }>(`${invoicesApi}/number-preview`, { billing_entity_id: series, client_id: clientId || null, client_entity_id: Number(values.client_entity_id) || null, issue_date: String(values.issue_date ?? "") }),
    enabled: series > 0,
  });
  if (!context.data || preset.isLoading) return <Loading />;
  const { seller, bill_to } = context.data;
  const groups = work.data ? choices(work.data) : null;
  const entity = String(values.billing_entity_id ?? "");
  const accounts = seller.billing_entity_data[entity]?.accounts ?? [];
  const buyers = Object.values(bill_to.client_entity_data?.byClient ?? {}).flat().filter((e) => e.active);

  const fields: Field[] = [
    { name: "client_id", label: t("Client"), type: "search", required: !clientId, load: async (q) => (await api.get<Page<{ id: number; name: string }>>("/api/v1/clients", { q, per_page: 20 })).items.map((c) => ({ value: c.id, label: c.name })) },
    { name: "bill_work", label: t("Bill unbilled work"), type: "switch" },
    { name: "project_ids", label: t("Projects"), type: "multi", options: context.data.projects.map((p) => ({ value: p.id, label: p.name })), help: t("None chosen: every project of the client."), showIf: (v) => Boolean(v.bill_work) },
    { name: "no_project", label: t("Only hours logged on the client, without a project"), type: "switch", showIf: (v) => Boolean(v.bill_work) },
    { name: "hours_layout", label: t("Group hours"), type: "choice", options: layouts(), showIf: (v) => Boolean(v.bill_work) },
    { name: "line_template", label: t("Text of the lines"), type: "text", help: t("Placeholders: date, project, task, person, note, each in braces."), showIf: (v) => Boolean(v.bill_work),
      presets: [{ label: t("Reset"), value: lineTemplates()[String(values.hours_layout || "task")] ?? "" }] },
    { name: "from", label: t("Work from"), type: "date", showIf: (v) => Boolean(v.bill_work) },
    { name: "to", label: t("Work to"), type: "date", showIf: (v) => Boolean(v.bill_work) },
    { name: "issue_date", label: t("Issue date"), type: "date" },
    { name: "due_date", label: t("Due date"), type: "date", help: t("Empty: as on the client's last invoice.") },
    ...(seller.billing_enabled
      ? ([
          { name: "billing_entity_id", label: t("From"), type: "choice", options: seller.billing_entities.map((e) => ({ value: e.id, label: e.short_name })) },
          { name: "payment_account_id", label: t("Pay to"), type: "choice", options: accounts.map((a) => ({ value: a.id, label: a.label })), showIf: (v) => Boolean(v.billing_entity_id) },
        ] as Field[])
      : []),
    ...(bill_to.client_entities_enabled && buyers.length
      ? ([{ name: "client_entity_id", label: t("Bill to"), type: "choice", options: buyers.map((e) => ({ value: e.id, label: e.legal_name })) }] as Field[])
      : []),
    { name: "number_set_now", label: t("Set the number now"), type: "switch", showIf: (v) => Boolean(v.billing_entity_id), help: t("Off: the series numbers the bill when it is issued.") },
    { name: "invoice_number", label: t("Invoice number"), type: "text", help: t("Empty: the next one.") },
    { name: "currency_code", label: t("Currency"), type: "text", maxLength: 3, help: t("Empty: the currency of the project or client.") },
    { name: "tax_rate", label: t("Tax rate (%)"), type: "number" },
    { name: "tax2_rate", label: t("Second tax rate (%)"), type: "number" },
    { name: "tax2_compound", label: t("The second tax is computed on the first"), type: "switch" },
    { name: "buyer_reference", label: t("Buyer reference"), type: "text" },
    { name: "notes", label: t("Notes"), type: "textarea" },
    { name: "terms", label: t("Terms"), type: "textarea" },
  ];

  const create = async (sent: Values) => {
    setTaken(null);
    const { bill_work, from, to, project_ids, client_id: _client, number_set_now, ...rest } = sent;
    if (number_set_now) rest.number_set_now = true;
    const header = Object.fromEntries(Object.entries(rest).filter(([, v]) => v !== "" && v !== null && v !== undefined));
    for (const name of ["billing_entity_id", "payment_account_id", "client_entity_id"]) if (header[name]) header[name] = Number(header[name]);
    if (!header.tax2_compound) delete header.tax2_compound;
    if (!header.no_project) delete header.no_project;
    let path = invoicesApi;
    let body: Record<string, unknown> = { ...header, client_id: clientId };
    if (bill_work) {
      path = `${invoicesApi}/from-work`;
      body = { ...body, tax2_compound: Boolean(header.tax2_compound), no_project: Boolean(header.no_project), project_ids: ((project_ids as (string | number)[]) ?? []).map(Number), from: from || null, to: to || null };
      for (const kind of kinds) body[kind] = (groups?.[kind] ?? []).filter((c) => !left.has(c.key)).map((c) => c.id);
    }
    try {
      await send(path, body);
    } catch (e) {
      if (e instanceof ApiError && e.code === "number_taken") {
        const data = e.data as { taken?: { number?: string; client?: string; date?: string } | null; next_free?: string } | null;
        const reference = [data?.taken?.number, data?.taken?.client, data?.taken?.date].filter(Boolean).join(" · ");
        setTaken({
          text: t("Number already taken by {invoice}", { invoice: reference }),
          nextFree: data?.next_free ?? "",
          path,
          body,
        });
        return;
      }
      throw e;
    }
  };

  const send = async (path: string, body: Record<string, unknown>) => {
    const reply = await api.post<{ invoice: { id: number }; warnings?: string[] }>(path, body);
    for (const warning of reply.warnings ?? []) toast(warning);
    await navigate(`/invoices/${reply.invoice.id}`);
  };

  const sendNextFree = async () => {
    if (!taken) return;
    const next = taken;
    setTaken(null);
    try {
      await send(next.path, { ...next.body, invoice_number: next.nextFree });
    } catch (e) {
      setTaken({ ...next, text: e instanceof Error ? e.message : String(e) });
    }
  };

  const headings = { time_entry_ids: t("Time"), cost_ids: t("Costs"), fee_ids: t("Fees"), expense_ids: t("Expenses"), good_ids: t("Goods") };
  const toggle = (key: string) =>
    setLeft((old) => {
      const next = new Set(old);
      if (!next.delete(key)) next.add(key);
      return next;
    });

  return (
    <Stack gap="large">
      <PageHead title={t("New Invoice")} back={{ to: "/invoices", label: t("Invoices") }} />
      <Card>
        <Form fields={fields} values={{ ...values, client_id: values.client_id ?? (preset.data ? { value: preset.data.client.id, label: preset.data.client.name } : null) }} onChange={setValues} onSubmit={create} submitLabel={t("Create Invoice")} noGuard>
          {number.data?.series && (
            <p>
              {t("Numbered by the series when issued:")} <strong data-raw="">{number.data.printed || number.data.number}</strong>
            </p>
          )}
          {taken && (
            <div role="alert" className="row">
              <span>{taken.text}</span>
              {taken.nextFree && (
                <Button onClick={() => void sendNextFree()}>
                  {t("Use next free: {number}", { number: taken.nextFree })}
                </Button>
              )}
            </div>
          )}
          {work.data && work.data.warnings.length > 0 && (
            <Stack>
              <h3>{t("Before you create")}</h3>
              {work.data.warnings.map((w) => (
                <p key={`${w.kind}-${w.text}`} className="muted" data-raw="">{w.text}</p>
              ))}
            </Stack>
          )}
          {Boolean(values.bill_work) && clientId > 0 && groups && (
            <Stack>
              {kinds.every((kind) => !groups[kind].length) && <p className="muted">{t("Nothing unbilled. The invoice starts empty.")}</p>}
              {kinds.filter((kind) => groups[kind].length).map((kind) => (
                <fieldset key={kind}>
                  <legend>{headings[kind]}</legend>
                  <table>
                    <tbody>
                      {groups[kind].map((c) => (
                        <tr key={c.key}>
                          <td>
                            <label>
                              <input type="checkbox" checked={!left.has(c.key)} onChange={() => toggle(c.key)} /> <span data-raw="">{c.label}</span>
                            </label>
                          </td>
                          <td className="muted">{c.detail}</td>
                          <td className="end">{c.value}</td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </fieldset>
              ))}
            </Stack>
          )}
        </Form>
      </Card>
    </Stack>
  );
}
