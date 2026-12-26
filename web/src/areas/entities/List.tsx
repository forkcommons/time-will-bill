import { api, Data, DataTable, LinkButton, Num, PageHead, Stack, t, type Page } from "../../kit";
import { legalEntitiesApi, StatusBadge } from "./parts.tsx";
import type { EntityListItem } from "./types/index.ts";

export default function LegalEntities() {
  const add = (
    <LinkButton to="/legal-entities/new" variant="primary">
      {t("Add entity")}
    </LinkButton>
  );
  return (
    <Stack gap="large">
      <PageHead
        title={t("Our legal entities")}
        sub={t("Who issues invoices: details, payment accounts, invoice defaults.")}
        actions={add}
      />
      <DataTable<EntityListItem>
        id="legal_entities"
        load={(params) => api.get<Page<EntityListItem>>(legalEntitiesApi, params)}
        rowLink={(entity) => `/legal-entities/${entity.id}`}
        columns={[
          { id: "short_name", label: t("Short name"), sort: true, render: (e) => <Data>{e.short_name}</Data> },
          { id: "legal_name", label: t("Legal name"), sort: true, render: (e) => <Data>{e.legal_name}</Data> },
          {
            id: "country",
            label: t("Country"),
            sort: true,
            render: (e) => (e.country ? <Data>{e.country}</Data> : <span className="muted">—</span>),
          },
          { id: "account_count", label: t("Payment accounts"), end: true, render: (e) => <Num value={e.account_count} /> },
          { id: "status", label: t("Status"), sort: true, render: (e) => <StatusBadge status={e.status} /> },
        ]}
        empty={{
          title: t("No legal entities yet"),
          text: t("Add the first legal entity to issue invoices from it."),
          action: add,
        }}
      />
    </Stack>
  );
}
