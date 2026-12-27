import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useSees, api, Card, ErrorBox, Form, LinkButton, Loading, PageHead, Stack, t, useToast, type Field, type Values } from "../../kit";

const settingsApi = "/api/v1/settings/datev";

const fields = (): Field[] => [
  { name: "datev_consultant_number", label: t("Consultant number (Berater-Nr)"), type: "text", required: true, maxLength: 7 },
  { name: "datev_client_number", label: t("Client number (Mandanten-Nr)"), type: "text", required: true, maxLength: 5 },
  { name: "datev_account_revenue", label: t("Revenue account"), type: "text" },
  { name: "datev_account_receivable", label: t("Receivables account"), type: "text" },
];

export default function Datev() {
  const sees = useSees();
  const client = useQueryClient();
  const toast = useToast();
  const q = useQuery({ queryKey: ["settings", "datev"], queryFn: () => api.get<Values>(settingsApi) });
  if (!q.data) return q.error ? <ErrorBox error={q.error} retry={() => void q.refetch()} /> : <Loading />;
  return (
    <Stack gap="large">
      <PageHead
        title={t("DATEV export")}
        sub={t("DATEV uses a file export (EXTF Buchungsstapel). Generate a CSV for sales bills that are sent or paid.")}
        back={{ to: "/einvoice", label: t("E-invoices") }}
        actions={sees.prices && <a className="btn primary" href="/api/v1/datev/export.csv" download>{t("Download DATEV CSV")}</a>}
      />
      <Card title={t("Firm data and accounts")}>
        <Form
          fields={fields()}
          values={q.data}
          onSubmit={async (next) => {
            await api.put(settingsApi, next);
            await client.invalidateQueries({ queryKey: ["settings", "datev"] });
            toast(t("Saved"));
          }}
        />
      </Card>
      <Card title={t("How the export works")}>
        <p className="muted">
          {t("Each bill that is sent or paid becomes one booking line: receivables on the debit side and revenue on the credit side. Download the CSV and import it into DATEV Unternehmen online.")}
        </p>
        <p><LinkButton to="/settings/datev">{t("DATEV settings")}</LinkButton></p>
      </Card>
    </Stack>
  );
}
