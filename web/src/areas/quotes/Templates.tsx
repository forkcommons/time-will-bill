import { useQuery } from "@tanstack/react-query";
import { api, Badge, Card, DateText, ErrorBox, LinkButton, Loading, Num, PageHead, Stack, t } from "../../kit";
import { templatesApi } from "./parts.tsx";
import type { QuoteTemplate } from "./types/index.ts";

export default function QuoteTemplates() {
  const query = useQuery({
    queryKey: ["quotes", "templates"],
    queryFn: () => api.get<{ templates: QuoteTemplate[] }>(templatesApi),
  });
  const templates = query.data?.templates ?? [];
  return (
    <Stack gap="large">
      <PageHead
        title={t("Quote Templates")}
        sub={t("Reusable presets for new quotes")}
        back={{ to: "/quotes", label: t("Quotes") }}
        actions={<LinkButton to="/quotes/templates/new" variant="primary">{t("Create Template")}</LinkButton>}
      />
      <ErrorBox error={query.error} />
      {query.isPending && <Loading />}
      <Card>
        {templates.length === 0 ? (
          <Stack>
            <h2>{t("No Quote Templates Yet")}</h2>
            <p className="muted">{t("Create a template to speed up quote creation.")}</p>
            <div><LinkButton to="/quotes/templates/new" variant="primary">{t("Create Template")}</LinkButton></div>
          </Stack>
        ) : (
          <div className="table-wrap">
            <table className="cards">
              <thead>
                <tr>
                  <th scope="col">{t("Name")}</th>
                  <th scope="col">{t("Currency")}</th>
                  <th scope="col" className="end">{t("Tax Rate")}</th>
                  <th scope="col" className="end">{t("Items")}</th>
                  <th scope="col" className="end">{t("Usage")}</th>
                  <th scope="col">{t("Visibility")}</th>
                  <th scope="col">{t("Created By")}</th>
                  <th scope="col">{t("Created")}</th>
                </tr>
              </thead>
              <tbody>
                {templates.map((template) => (
                  <tr key={template.id}>
                    <td data-label={t("Name")}>
                      <strong data-raw="">{template.name}</strong>
                      {template.description && <div className="muted" data-raw="">{template.description}</div>}
                    </td>
                    <td data-label={t("Currency")} data-raw="">{template.default_currency_code}</td>
                    <td data-label={t("Tax Rate")} className="end"><span data-fmt="">{template.default_tax_rate}%</span></td>
                    <td data-label={t("Items")} className="end"><Num value={template.default_items.length} /></td>
                    <td data-label={t("Usage")} className="end"><Num value={template.usage_count} /></td>
                    <td data-label={t("Visibility")}>
                      {template.is_public ? <Badge tone="good">{t("Public")}</Badge> : <Badge>{t("Private")}</Badge>}
                    </td>
                    <td data-label={t("Created By")} data-raw="">{template.creator ?? "—"}</td>
                    <td data-label={t("Created")}><DateText value={template.created_at} /></td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </Card>
    </Stack>
  );
}
