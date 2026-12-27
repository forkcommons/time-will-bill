import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import {
  api,
  Badge,
  Button,
  Card,
  Data,
  EmptyState,
  ErrorBox,
  Grid,
  LinkButton,
  Loading,
  PageHead,
  Stack,
  t,
  useMe,
  useToast,
} from "../../kit";
import { triggerLabel, V1 } from "./parts.tsx";
import type { Rule, Template } from "./types/index.ts";

export default function WorkflowTemplates() {
  const me = useMe();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const query = useQuery({
    queryKey: ["workflows", "templates"],
    queryFn: () => api.get<{ templates: Template[] }>(`${V1}/templates`),
  });
  const applyTemplate = async (template: Template) => {
    try {
      const reply = await api.post<{ workflow: Rule; workflow_id: number }>(`${V1}/templates/${template.id}/use`, {});
      await client.invalidateQueries({ queryKey: ["workflows"] });
      toast(t("Workflow created from template"));
      await navigate(`/workflows/${reply.workflow.id}/edit`);
    } catch (error) {
      toast(error instanceof Error ? error.message : t("Something went wrong. Please try again."), { tone: "bad" });
    }
  };
  const templates = query.data?.templates ?? [];
  return (
    <Stack gap="large">
      <PageHead
        title={t("Workflow Templates")}
        sub={t("Start from a preset automation rule")}
        back={{ to: "/workflows", label: t("Workflows") }}
        actions={me.user.is_admin ? <LinkButton to="/workflows/templates/new" variant="primary">{t("New Template")}</LinkButton> : undefined}
      />
      <ErrorBox error={query.error} retry={() => void query.refetch()} />
      {query.isPending ? (
        <Loading />
      ) : templates.length === 0 ? (
        <EmptyState title={t("No templates available")} text={t("Ask an administrator to add workflow templates to the library.")} />
      ) : (
        <Grid min={16}>
          {templates.map((template) => {
            const trigger = triggerLabel(template.trigger_type);
            return (
              <Card key={template.id}>
                <Stack>
                  <div>
                    <h3>
                      <Data>{template.name}</Data>
                    </h3>
                    {template.category && <Badge tone="info">{template.category}</Badge>}
                  </div>
                  {template.description && (
                    <p className="muted">
                      <Data>{template.description}</Data>
                    </p>
                  )}
                  <p className="muted">
                    {t("Trigger:")} {trigger ?? <Data>{template.trigger_type}</Data>}
                  </p>
                  <p className="muted">{t("Used {count} times", { count: template.usage_count })}</p>
                  <div className="row">
                    <Button variant="primary" small onClick={() => void applyTemplate(template)}>
                      {t("Use Template")}
                    </Button>
                    {me.user.is_admin && (
                      <LinkButton to={`/workflows/templates/${template.id}/edit`} small>
                        {t("Edit")}
                      </LinkButton>
                    )}
                  </div>
                </Stack>
              </Card>
            );
          })}
        </Grid>
      )}
    </Stack>
  );
}
