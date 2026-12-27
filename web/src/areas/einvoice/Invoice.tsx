import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useParams } from "react-router";
import { useSees,
  api, ApiError, Badge, Button, Card, Data, DateText, EmptyState, ErrorBox, Facts, Grid, LinkButton, Loading, PageHead, Stack, t, useToast,
  type Tone,
} from "../../kit";
import type { InvoiceEinvoice, PeppolTransmission, SdiTransmission } from "./types/index.ts";

const base = (id: string) => `/api/v1/invoices/${id}`;

const FINAL_SDI = ["delivered", "not_delivered", "rejected", "accepted", "refused", "expired", "failed"];

function tone(status: string): Tone {
  if (["sent", "delivered", "accepted"].includes(status)) return "good";
  if (["failed", "rejected", "refused", "expired", "not_delivered"].includes(status)) return "bad";
  if (["pending", "issued"].includes(status)) return "warn";
  return "neutral";
}

function StatusBadge({ status }: { status: string }) {
  return <Badge tone={tone(status)}>{status}</Badge>;
}

function PeppolHistory({ rows }: { rows: PeppolTransmission[] }) {
  if (!rows.length) return <EmptyState title={t("No Peppol sends yet")} text={t("Send this bill through Peppol to see the history here.")} />;
  return (
    <table className="cards">
      <thead>
        <tr>
          <th scope="col">{t("Status")}</th>
          <th scope="col">{t("Provider")}</th>
          <th scope="col">{t("Message ID")}</th>
          <th scope="col">{t("Error")}</th>
          <th scope="col">{t("Created")}</th>
          <th scope="col">{t("Sent")}</th>
        </tr>
      </thead>
      <tbody>
        {rows.map((row) => (
          <tr key={row.id}>
            <td data-label={t("Status")}><StatusBadge status={row.status} /></td>
            <td data-label={t("Provider")}><Data>{row.provider}</Data></td>
            <td data-label={t("Message ID")}>{row.message_id ? <Data>{row.message_id}</Data> : "—"}</td>
            <td data-label={t("Error")}>{row.error_message ? <Data>{row.error_message}</Data> : "—"}</td>
            <td data-label={t("Created")}><DateText value={row.created_at} /></td>
            <td data-label={t("Sent")}><DateText value={row.sent_at} /></td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

function SdiHistory({ rows, onRefresh, busy }: { rows: SdiTransmission[]; onRefresh: (row: SdiTransmission) => void; busy: number | null }) {
  if (!rows.length) return <EmptyState title={t("No SDI sends yet")} text={t("Send this bill to the Italian SDI to see the history here.")} />;
  return (
    <table className="cards">
      <thead>
        <tr>
          <th scope="col">{t("Status")}</th>
          <th scope="col">{t("Format")}</th>
          <th scope="col">{t("File")}</th>
          <th scope="col">{t("SDI ID")}</th>
          <th scope="col">{t("Error")}</th>
          <th scope="col">{t("Created")}</th>
          <th scope="col">{t("Sent")}</th>
          <th scope="col" />
        </tr>
      </thead>
      <tbody>
        {rows.map((row) => (
          <tr key={row.id}>
            <td data-label={t("Status")}><StatusBadge status={row.status} /></td>
            <td data-label={t("Format")}>{row.formato ? <Data>{row.formato}</Data> : "—"}</td>
            <td data-label={t("File")}>{row.filename ? <Data>{row.filename}</Data> : "—"}</td>
            <td data-label={t("SDI ID")}>{row.sdi_identifier ? <Data>{row.sdi_identifier}</Data> : "—"}</td>
            <td data-label={t("Error")}>{row.error_message ? <Data>{row.error_message}</Data> : "—"}</td>
            <td data-label={t("Created")}><DateText value={row.created_at} /></td>
            <td data-label={t("Sent")}><DateText value={row.sent_at} /></td>
            <td className="end">
              {!FINAL_SDI.includes(row.status) && row.message_id && (
                <Button small disabled={busy === row.id} onClick={() => onRefresh(row)}>{t("Refresh")}</Button>
              )}
            </td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

export default function InvoiceEInvoice() {
  const sees = useSees();
  const { id = "" } = useParams();
  const toast = useToast();
  const [busy, setBusy] = useState<string | null>(null);
  const [refreshId, setRefreshId] = useState<number | null>(null);
  const [error, setError] = useState<{ message: string; detail: string | null } | null>(null);
  const query = useQuery({
    queryKey: ["einvoice-invoice", id],
    queryFn: () => api.get<InvoiceEinvoice>(`${base(id)}/einvoice`),
  });
  if (!query.data) return query.error ? <ErrorBox error={query.error} retry={() => void query.refetch()} /> : <Loading />;
  const data = query.data;

  const act = async (name: string, call: () => Promise<unknown>, done: string) => {
    setBusy(name);
    setError(null);
    try {
      await call();
      await query.refetch();
      toast(done);
    } catch (e) {
      const detail = e instanceof ApiError ? ((e.data as { detail?: string } | null)?.detail ?? null) : null;
      setError({ message: e instanceof Error ? e.message : t("Something went wrong. Please try again."), detail });
    } finally {
      setBusy(null);
    }
  };

  const refresh = (row: SdiTransmission) => {
    setRefreshId(row.id);
    void act("refresh", () => api.post(`/api/v1/invoices/sdi/${row.id}/refresh`, {}), t("Transmission status refreshed")).finally(() => setRefreshId(null));
  };

  return (
    <Stack gap="large">
      <PageHead
        title={t("E-invoice")}
        sub={<Data>{data.number}</Data>}
        back={{ to: `/invoices/${id}`, label: t("Bill") }}
        actions={
          <>
            {sees.prices && <a className="btn" href={`${base(id)}/ubl`} download>{t("Download UBL")}</a>}
            {sees.prices && <a className="btn" href={`${base(id)}/xrechnung`} download>{t("Download XRechnung")}</a>}
            {sees.prices && <a className="btn" href={`${base(id)}/fatturapa`} download>{t("Download FatturaPA")}</a>}
          </>
        }
      />
      {error && (
        <div className="error-box" role="alert">
          <span data-raw="">{error.message}</span>
          {error.detail && <p data-raw="">{error.detail}</p>}
        </div>
      )}
      {data.peppol_compliance_warnings.length > 0 && (
        <Card title={t("Peppol compliance")}>
          <Stack>
            {data.peppol_compliance_warnings.map((warning) => (
              <Badge key={warning} tone="warn"><Data>{warning}</Data></Badge>
            ))}
          </Stack>
        </Card>
      )}
      <Grid min={16}>
        <Card title={t("Peppol")}>
          <Stack>
            <Facts
              items={[
                [t("Peppol is enabled"), data.peppol_enabled ? t("Yes") : t("No")],
                [t("Client has a Peppol address"), data.peppol_recipient_ready ? t("Yes") : t("No")],
              ]}
            />
            {!data.peppol_enabled && <p className="muted">{t("Peppol sending is off. An administrator can turn it on in the settings.")}</p>}
            {data.peppol_enabled && !data.peppol_recipient_ready && (
              <p className="muted">{t("The client has no Peppol endpoint and scheme. Add peppol_endpoint_id and peppol_scheme_id to the client's custom fields.")}</p>
            )}
            <div className="row">
              <Button
                variant="primary"
                disabled={busy !== null || !data.peppol_enabled} title={data.peppol_enabled ? undefined : t("Peppol is not switched on")}
                onClick={() => void act("peppol", () => api.post(`${base(id)}/send-peppol`, {}), t("Invoice sent via Peppol"))}
              >
                {t("Send via Peppol")}
              </Button>
            </div>
          </Stack>
        </Card>
        <Card title={t("Italian SDI")}>
          <Stack>
            <Facts
              items={[
                [t("SDI is enabled"), data.sdi_enabled ? t("Yes") : t("No")],
                [t("Client has an SDI code or PEC"), data.sdi_recipient_ready ? t("Yes") : t("No")],
              ]}
            />
            {!data.sdi_enabled && <p className="muted">{t("SDI sending is off. An administrator can turn it on in the settings.")}</p>}
            <div className="row">
              <Button
                variant="primary"
                disabled={busy !== null || !data.sdi_enabled} title={data.sdi_enabled ? undefined : t("SDI is not switched on")}
                onClick={() => void act("sdi", () => api.post(`${base(id)}/send-sdi`, {}), t("Invoice sent via SDI"))}
              >
                {t("Send via SDI")}
              </Button>
            </div>
          </Stack>
        </Card>
      </Grid>
      <Card title={t("Peppol history")}>
        <PeppolHistory rows={data.peppol_history} />
      </Card>
      <Card title={t("SDI history")}>
        <SdiHistory rows={data.sdi_history} onRefresh={refresh} busy={refreshId} />
      </Card>
      <div className="row">
        <LinkButton to={`/invoices/${id}`}>{t("Back to bill")}</LinkButton>
        <LinkButton to="/einvoice">{t("E-invoices")}</LinkButton>
      </div>
    </Stack>
  );
}
