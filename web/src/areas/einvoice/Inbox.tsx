import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useSees,
  api, Badge, Button, Card, Data, DataTable, DateText, Dialog, ErrorBox, Facts, LinkButton, Loading, Money, PageHead,
  Stack, t, useCan, type Page, type Tone,
} from "../../kit";
import type { InboundDocument } from "./types/index.ts";

const inboxApi = "/api/v1/peppol-inbox";

function statusLabel(status: string): string {
  if (status === "new") return t("New");
  if (status === "acknowledged") return t("Acknowledged");
  if (status === "error") return t("Error");
  return status;
}

function statusTone(status: string): Tone {
  if (status === "acknowledged") return "good";
  if (status === "error") return "bad";
  return "info";
}

function TypeText({ value }: { value: string | null }) {
  if (!value) return <span className="muted">—</span>;
  if (value === "invoice") return <Data>{t("Invoice")}</Data>;
  if (value === "credit_note") return <Data>{t("Credit note")}</Data>;
  return <Data>{value}</Data>;
}

function DocumentDialog({ id, onClose }: { id: number | null; onClose: () => void }) {
  const sees = useSees();
  const query = useQuery({
    queryKey: ["einvoice-inbox", "one", id],
    queryFn: () => api.get<{ document: InboundDocument }>(`${inboxApi}/${id}`),
    enabled: id !== null,
  });
  const doc = query.data?.document;
  return (
    <Dialog
      open={id !== null}
      title={t("Inbound Peppol document")}
      onClose={onClose}
      wide
      actions={<Button onClick={onClose}>{t("Back")}</Button>}
    >
      {query.isPending && <Loading />}
      <ErrorBox error={query.error} retry={() => void query.refetch()} />
      {doc && (
        <Stack gap="large">
          <Facts
            items={[
              [t("External ID"), <Data>{doc.external_id}</Data>],
              [t("Type"), <TypeText value={doc.document_type} />],
              [t("Number"), doc.document_number ? <Data>{doc.document_number}</Data> : "—"],
              [t("Issue date"), <DateText value={doc.issue_date} />],
              [t("Amount"), <Money value={doc.total_amount} currency={doc.currency ?? undefined} />],
              [t("Status"), <Badge tone={statusTone(doc.status)}>{statusLabel(doc.status)}</Badge>],
              [t("Provider"), <Data>{doc.provider}</Data>],
              [t("Processed status"), doc.processed_status ? <Data>{doc.processed_status}</Data> : "—"],
              [t("Supplier Peppol ID"), doc.partner_peppol_id ? <Data>{doc.partner_peppol_id}</Data> : "—"],
              [t("Owner Peppol ID"), doc.owner_peppol_id ? <Data>{doc.owner_peppol_id}</Data> : "—"],
              [t("Matched client"), doc.matched_client_name ? <Data>{doc.matched_client_name}</Data> : t("No match")],
              [t("Received"), <DateText value={doc.created_at} />],
              [t("Acknowledged"), <DateText value={doc.acknowledged_at} />],
            ]}
          />
          {doc.error_message && (
            <div className="error-box" role="alert"><Data>{doc.error_message}</Data></div>
          )}
          <div className="row">
            {doc.has_ubl ? (
              sees.prices && <a className="btn primary" href={`${inboxApi}/${doc.id}/ubl`} download>{t("Download UBL")}</a>
            ) : (
              <span className="muted">{t("No UBL XML is stored for this document.")}</span>
            )}
          </div>
          {doc.ubl_xml && (
            <Stack>
              <h3>{t("UBL preview")}</h3>
              <pre data-raw="" className="code">{doc.ubl_xml.slice(0, 8000)}</pre>
            </Stack>
          )}
        </Stack>
      )}
    </Dialog>
  );
}

export default function Inbox() {
  const client = useQueryClient();
  const can = useCan();
  const [openId, setOpenId] = useState<number | null>(null);
  const [polling, setPolling] = useState(false);
  const [result, setResult] = useState<string | null>(null);
  const [error, setError] = useState<unknown>(null);

  const poll = async () => {
    setPolling(true);
    setError(null);
    setResult(null);
    try {
      const reply = await api.post<{ ok: boolean; fetched?: number; created?: number; updated?: number; acked?: number; skipped?: boolean; error?: string }>(`${inboxApi}/poll`, {});
      if (reply.skipped) {
        setResult(t("Peppol inbox polling is disabled. Enable it in Peppol settings."));
      } else if (reply.ok) {
        setResult(t("Peppol inbox poll finished: {fetched} fetched, {created} new, {updated} updated.", {
          fetched: reply.fetched ?? 0,
          created: reply.created ?? 0,
          updated: reply.updated ?? 0,
        }));
        await client.invalidateQueries({ queryKey: ["einvoice-inbox"] });
      } else {
        setResult(t("Peppol inbox poll completed with errors."));
      }
    } catch (e) {
      setError(e);
    } finally {
      setPolling(false);
    }
  };

  const canPoll = can({ permission: "send_invoices" });
  return (
    <Stack gap="large">
      <PageHead
        title={t("E-invoices")}
        sub={t("Incoming Peppol documents, the Peppol setup and the DATEV export.")}
        actions={
          <>
            <LinkButton to="/invoices">{t("Invoices")}</LinkButton>
            {canPoll && <Button variant="primary" disabled={polling} onClick={() => void poll()}>{t("Poll now")}</Button>}
          </>
        }
      />
      <ErrorBox error={error} />
      {result && <p role="status" className="muted">{result}</p>}
      <Card title={t("Peppol Inbox")} actions={<LinkButton to="/invoices" small>{t("Invoices")}</LinkButton>}>
        <DataTable<InboundDocument>
          id="einvoice-inbox"
          load={(params) => api.get<Page<InboundDocument>>(inboxApi, params)}
          search={false}
          filters={[{
            name: "status",
            label: t("Status"),
            options: [
              { value: "new", label: t("New") },
              { value: "acknowledged", label: t("Acknowledged") },
              { value: "error", label: t("Error") },
            ],
          }]}
          columns={[
            { id: "created_at", label: t("Received"), render: (d) => <DateText value={d.created_at} /> },
            { id: "document_number", label: t("Number"), render: (d) => (d.document_number ? <Data>{d.document_number}</Data> : "—") },
            { id: "document_type", label: t("Type"), render: (d) => <TypeText value={d.document_type} /> },
            { id: "partner_peppol_id", label: t("Supplier Peppol ID"), render: (d) => (d.partner_peppol_id ? <Data>{d.partner_peppol_id}</Data> : "—") },
            { id: "total_amount", label: t("Amount"), end: true, render: (d) => <Money value={d.total_amount} currency={d.currency ?? undefined} /> },
            { id: "status", label: t("Status"), render: (d) => <Badge tone={statusTone(d.status)}>{statusLabel(d.status)}</Badge> },
            { id: "matched_client", label: t("Matched client"), render: (d) => (d.matched_client_name ? <Data>{d.matched_client_name}</Data> : "—") },
            { id: "actions", label: t("Actions"), render: (d) => <Button small onClick={() => setOpenId(d.id)}>{t("View")}</Button> },
          ]}
          empty={{
            title: t("No inbound Peppol documents yet."),
            text: t("Documents you receive through Peppol appear here. Set up the bridge to start receiving."),
            action: <LinkButton to="/einvoice/setup" variant="primary">{t("Peppol setup")}</LinkButton>,
          }}
        />
      </Card>
      <DocumentDialog id={openId} onClose={() => setOpenId(null)} />
    </Stack>
  );
}
