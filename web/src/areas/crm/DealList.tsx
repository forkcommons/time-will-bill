import { api, Card, DataTable, DateText, LinkButton, Money, PageHead, Stack, t, type Page } from "../../kit";
import { dealsApi, DealStatusBadge, StageBadge, stageOptions } from "./parts.tsx";
import type { Deal } from "./types/index.ts";

export default function DealList() {
  return (
    <Stack gap="large">
      <PageHead
        title={t("Deals")}
        sub={t("Manage your sales pipeline")}
        actions={
          <>
            <LinkButton to="/deals/new" variant="primary">{t("New Deal")}</LinkButton>
            <LinkButton to="/deals/pipeline">{t("Pipeline View")}</LinkButton>
            <LinkButton to="/deals/forecast">{t("Forecast")}</LinkButton>
          </>
        }
      />
      <Card>
        <DataTable<Deal>
          id="deals"
          load={(params) => api.get<Page<Deal>>(dealsApi, params)}
          filters={[
            {
              name: "status",
              label: t("Status"),
              options: [
                { value: "all", label: t("All Statuses") },
                { value: "open", label: t("Open") },
                { value: "won", label: t("Won") },
                { value: "lost", label: t("Lost") },
              ],
            },
            { name: "stage", label: t("Stage"), options: stageOptions() },
          ]}
          rowLink={(deal) => `/deals/${deal.id}`}
          columns={[
            { id: "name", label: t("Deal Name"), sort: true, render: (d) => <span data-raw="">{d.name}</span> },
            { id: "client", label: t("Client"), render: (d) => <span data-raw="">{d.client_name ?? "—"}</span> },
            { id: "stage", label: t("Stage"), sort: true, render: (d) => <StageBadge stage={d.stage} /> },
            { id: "status", label: t("Status"), sort: true, render: (d) => <DealStatusBadge status={d.status} /> },
            {
              id: "value",
              label: t("Value"),
              sort: true,
              end: true,
              render: (d) => (d.value === null ? "—" : <Money value={d.value} currency={d.currency_code} />),
            },
            { id: "probability", label: t("Probability"), end: true, render: (d) => (d.probability === null ? "—" : <span data-fmt="">{d.probability}%</span>) },
            { id: "expected_close_date", label: t("Expected Close"), sort: true, render: (d) => <DateText value={d.expected_close_date} /> },
          ]}
          empty={{
            title: t("No Deals Yet"),
            text: t("Deals help you manage your sales pipeline from first contact to close. Create your first deal to get started!"),
            action: <LinkButton to="/deals/new" variant="primary">{t("Create First Deal")}</LinkButton>,
          }}
        />
      </Card>
    </Stack>
  );
}
