import { useSearchParams } from "react-router";
import { api, Card, DataTable, LinkButton, Money, Num, PageHead, Stack, t, type Page } from "../../kit";
import { leadsApi, LeadStatusBadge, leadStatusOptions } from "./parts.tsx";
import type { Lead } from "./types/index.ts";

export default function LeadList() {
  const [address, setAddress] = useSearchParams();
  const source = address.get("source") ?? "";
  return (
    <Stack gap="large">
      <PageHead
        title={t("Leads")}
        sub={t("Manage potential clients")}
        actions={
          <>
            <LinkButton to="/leads/new" variant="primary">{t("New Lead")}</LinkButton>
            <LinkButton to="/leads/analytics/sources">{t("Source Analytics")}</LinkButton>
          </>
        }
      />
      <Card>
        <label className="field">
          <span>{t("Source")}</span>
          <input
            type="text"
            value={source}
            placeholder={t("Website, referral...")}
            onChange={(e) => {
              const next = new URLSearchParams(address);
              if (e.target.value) next.set("source", e.target.value);
              else next.delete("source");
              setAddress(next, { replace: true });
            }}
          />
        </label>
        <DataTable<Lead>
          id="leads"
          load={(params) => api.get<Page<Lead>>(leadsApi, { ...params, source })}
          filters={[
            {
              name: "status",
              label: t("Status"),
              options: [{ value: "all", label: t("All Statuses") }, ...leadStatusOptions()],
            },
          ]}
          rowLink={(lead) => `/leads/${lead.id}`}
          columns={[
            { id: "first_name", label: t("Name"), sort: true, render: (l) => <span data-raw="">{l.full_name}</span> },
            { id: "company_name", label: t("Company"), sort: true, render: (l) => <span data-raw="">{l.company_name ?? "—"}</span> },
            { id: "email", label: t("Email"), render: (l) => <span data-raw="">{l.email ?? "—"}</span> },
            { id: "status", label: t("Status"), sort: true, render: (l) => <LeadStatusBadge status={l.status} /> },
            { id: "score", label: t("Score"), sort: true, end: true, render: (l) => <Num value={l.score} /> },
            { id: "source", label: t("Source"), sort: true, render: (l) => <span data-raw="">{l.source ?? "—"}</span> },
            {
              id: "estimated_value",
              label: t("Estimated Value"),
              sort: true,
              end: true,
              render: (l) => (l.estimated_value === null ? "—" : <Money value={l.estimated_value} currency={l.currency_code} />),
            },
          ]}
          empty={{
            title: t("No Leads Yet"),
            text: t("Leads help you track potential clients before they become customers. Create your first lead to get started!"),
            action: <LinkButton to="/leads/new" variant="primary">{t("Create First Lead")}</LinkButton>,
          }}
        />
      </Card>
    </Stack>
  );
}
