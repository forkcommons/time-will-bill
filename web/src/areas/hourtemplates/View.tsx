import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import { api, Button, Card, ConfirmDelete, DateText, ErrorBox, Facts, Hours, LinkButton, Loading, PageHead, Stack, t, useLive, useToast } from "../../kit";
import { templatesApi, useTemplateAction } from "./parts.tsx";
import type { Template } from "./types/index.ts";

export default function TemplateView() {
  const { id } = useParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const applyTemplate = useTemplateAction();
  const [asking, setAsking] = useState(false);
  const query = useQuery({
    queryKey: ["hourtemplates", "one", id],
    queryFn: () => api.get<{ template: Template }>(`${templatesApi}/${id}`),
  });
  useLive("time_entry_template.", () => void query.refetch());
  if (!query.data) return query.error ? <ErrorBox error={query.error} retry={() => void query.refetch()} /> : <Loading />;
  const template = query.data.template;
  const remove = async () => {
    await api.del(`${templatesApi}/${template.id}`);
    toast(t("Template deleted successfully"));
    await client.invalidateQueries({ queryKey: ["hourtemplates"], predicate: (q) => !(q.queryKey[1] === "one" && q.queryKey[2] === String(template.id)) });
    await navigate("/templates");
  };
  return (
    <Stack gap="large">
      <PageHead
        title={template.name}
        raw
        sub={t("View time entry template details")}
        back={{ to: "/templates", label: t("Back to Templates") }}
        actions={
          <>
            <Button variant="primary" onClick={() => void applyTemplate(template.id)}>{t("Use Template")}</Button>
            <LinkButton to={`/templates/${template.id}/edit`}>{t("Edit")}</LinkButton>
            <Button variant="danger" onClick={() => setAsking(true)}>{t("Delete")}</Button>
          </>
        }
      />
      <Card title={t("Template Details")}>
        <Facts
          items={[
            [t("Name"), <span data-raw="">{template.name}</span>],
            ...(template.description ? ([[t("Description"), <span data-raw="" style={{ whiteSpace: "pre-wrap" }}>{template.description}</span>]] as [string, React.ReactNode][]) : []),
            [t("Project"), template.project_name ? <span data-raw="">{template.project_name}</span> : <span className="muted">{t("No project")}</span>],
            [t("Task"), template.task_name ? <span data-raw="">{template.task_name}</span> : <span className="muted">—</span>],
            [t("Default Duration"), template.default_duration === null ? <span className="muted">—</span> : <Hours hours={template.default_duration} />],
            [t("Tags"), template.tags ? <span data-raw="">{template.tags}</span> : <span className="muted">—</span>],
            [t("Billable"), template.billable ? t("Yes") : t("No")],
            ...(template.default_notes ? ([[t("Default Notes"), <span data-raw="" style={{ whiteSpace: "pre-wrap" }}>{template.default_notes}</span>]] as [string, React.ReactNode][]) : []),
          ]}
        />
      </Card>
      <Card title={t("Usage Statistics")}>
        <Facts
          items={[
            [t("Times Used"), template.usage_count],
            [t("Last Used"), <DateText value={template.last_used_at} />],
            [t("Created"), <DateText value={template.created_at} />],
            [t("Last Updated"), <DateText value={template.updated_at} />],
          ]}
        />
      </Card>
      <ConfirmDelete
        open={asking}
        title={t("Delete Template")}
        lost={t("Are you sure you want to delete this template?") + " " + t("The template and its defaults are lost. Time entries already made with it stay.")}
        onClose={() => setAsking(false)}
        onDelete={remove}
      />
    </Stack>
  );
}
