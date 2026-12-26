import { api, Badge, Data, DataTable, DateText, LinkButton, PageHead, Stack, t, type Page } from "../../kit";
import type { TaxRule } from "./types/index.ts";

export const taxRulesApi = "/api/v1/tax-rules";

/** Whom a rule is for. A project goes before a client. */
function For({ rule }: { rule: TaxRule }) {
  if (rule.project_name) return <Data>{rule.project_name}</Data>;
  if (rule.client_name) return <Data>{rule.client_name}</Data>;
  return <span className="muted">{t("No client or project")}</span>;
}

function Period({ rule }: { rule: TaxRule }) {
  if (!rule.start_date && !rule.end_date) return <span className="muted">{t("Always")}</span>;
  return (
    <>
      <DateText value={rule.start_date} /> – <DateText value={rule.end_date} />
    </>
  );
}

export default function TaxRuleList() {
  const add = <LinkButton to="/tax-rules/new" variant="primary">{t("New tax rule")}</LinkButton>;
  return (
    <Stack gap="large">
      <PageHead title={t("Tax rules")} sub={t("A rule puts its tax rate on the bills of one project or client. Of several rules the highest rate counts.")} actions={add} />
      <DataTable<TaxRule>
        id="tax_rules"
        load={(params) => api.get<Page<TaxRule>>(taxRulesApi, params)}
        rowLink={(rule) => `/tax-rules/${rule.id}`}
        columns={[
          { id: "name", label: t("Name"), sort: true, render: (r) => <Data>{r.name}</Data> },
          { id: "rate_percent", label: t("Rate"), sort: true, end: true, render: (r) => <span data-fmt="">{r.rate_percent}%</span> },
          { id: "for", label: t("Applies to"), render: (r) => <For rule={r} /> },
          { id: "period", label: t("Valid"), render: (r) => <Period rule={r} /> },
          { id: "active", label: t("Status"), render: (r) => <Badge tone={r.active ? "good" : "neutral"}>{r.active ? t("Active") : t("Inactive")}</Badge> },
        ]}
        empty={{ title: t("No tax rules yet"), text: t("Without a rule a bill takes the tax rate of the project or client."), action: add }}
      />
    </Stack>
  );
}
