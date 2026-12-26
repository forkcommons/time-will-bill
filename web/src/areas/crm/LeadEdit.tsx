import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import { api, Card, ErrorBox, Form, Loading, PageHead, Stack, t, useSettings, useToast } from "../../kit";
import { leadBody, leadFields } from "./LeadCreate.tsx";
import { leadsApi } from "./parts.tsx";
import type { Lead } from "./types/index.ts";

export default function LeadEdit() {
  const { id = "" } = useParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const settings = useSettings();
  const query = useQuery({
    queryKey: ["leads", "one", id],
    queryFn: () => api.get<{ lead: Lead }>(`${leadsApi}/${encodeURIComponent(id)}`),
  });
  if (query.error) return <ErrorBox error={query.error} retry={() => void query.refetch()} />;
  if (!query.data) return <Loading />;
  const lead = query.data.lead;
  return (
    <Stack gap="large">
      <PageHead
        title={t("Edit Lead")}
        sub={lead.display_name}
        back={{ to: `/leads/${lead.id}`, label: t("Leads") }}
      />
      <Card>
        <Form
          fields={leadFields(settings.currency, lead.currency_code)}
          values={{
            first_name: lead.first_name,
            last_name: lead.last_name,
            company_name: lead.company_name,
            email: lead.email,
            phone: lead.phone,
            title: lead.title,
            source: lead.source,
            status: lead.status,
            score: lead.score,
            estimated_value: lead.estimated_value,
            currency_code: lead.currency_code,
            notes: lead.notes,
            tags: lead.tags,
          }}
          submitLabel={t("Save Lead")}
          cancelLabel={t("Cancel")}
          onCancel={() => void navigate(`/leads/${lead.id}`)}
          onSubmit={async (values) => {
            await api.put(`${leadsApi}/${lead.id}`, leadBody(values));
            await client.invalidateQueries({ queryKey: ["leads"] });
            toast(t("Lead updated successfully"));
            await navigate(`/leads/${lead.id}`);
          }}
        />
      </Card>
    </Stack>
  );
}
