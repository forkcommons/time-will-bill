import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  Badge,
  Button,
  Card,
  ConfirmDelete,
  Data,
  EmptyState,
  ErrorBox,
  Form,
  LinkButton,
  Loading,
  PageHead,
  Row,
  Stack,
  t,
  useToast,
  type Values,
} from "../../kit";
import { integrationsApi, projectOptions } from "./parts.tsx";
import type { ActivityWatchRule } from "./types/index.ts";

interface RulesReply {
  rules: ActivityWatchRule[];
  projects: { id: number; name: string }[];
  pattern_types: string[];
}

export default function ActivityWatchRules() {
  const client = useQueryClient();
  const toast = useToast();
  const [deleting, setDeleting] = useState<ActivityWatchRule | null>(null);
  const query = useQuery({
    queryKey: ["links", "aw_rules"],
    queryFn: () => api.get<RulesReply>(`${integrationsApi}/activitywatch/rules`),
  });
  if (query.isPending) return <Loading />;
  if (query.error) return <ErrorBox error={query.error} retry={() => void query.refetch()} />;
  const data = query.data!;
  const refresh = () => client.invalidateQueries({ queryKey: ["links", "aw_rules"] });
  const projectName = (id: number | null) =>
    id === null ? t("Default project") : data.projects.find((p) => p.id === id)?.name ?? String(id);
  return (
    <Stack gap="large">
      <PageHead
        title={t("ActivityWatch Rules")}
        sub={t("Map apps and URLs to projects")}
        back={{ to: "/integrations/activitywatch/setup", label: t("ActivityWatch Setup") }}
        actions={
          <Row>
            <LinkButton to="/integrations/activitywatch/setup" small>{t("Setup")}</LinkButton>
            <LinkButton to="/integrations/activitywatch/inbox" small>{t("Review inbox")}</LinkButton>
          </Row>
        }
      />
      <Card title={t("Your rules")}>
        {data.rules.length === 0 ? (
          <EmptyState title={t("No rules yet")} text={t("Unmatched events use the default project.")} />
        ) : (
          <Stack gap="small">
            {data.rules.map((rule) => (
              <div key={rule.id} className="row" style={{ justifyContent: "space-between", alignItems: "flex-start" }}>
                <Stack gap="small">
                  <strong><Data>{rule.name}</Data></strong>
                  <span className="muted">
                    <Data>{`${rule.pattern_type}: ${rule.pattern_value}`}</Data>
                  </span>
                  <span className="row">
                    <Badge tone="neutral"><Data>{`#${rule.priority}`}</Data></Badge>
                    <Badge tone="info"><Data>{projectName(rule.project_id)}</Data></Badge>
                    <Badge tone={rule.billable ? "good" : "neutral"}>{rule.billable ? t("Billable") : t("Non-billable")}</Badge>
                  </span>
                </Stack>
                <Button small variant="danger" onClick={() => setDeleting(rule)}>{t("Delete")}</Button>
              </div>
            ))}
          </Stack>
        )}
      </Card>
      <Card title={t("Add rule")}>
        <Form
          fields={[
            { name: "name", label: t("Name"), type: "text", required: true },
            {
              name: "pattern_type",
              label: t("Pattern type"),
              type: "choice",
              options: [
                { value: "app", label: t("App contains") },
                { value: "domain", label: t("URL or domain contains") },
                { value: "title_regex", label: t("Title regular expression") },
                { value: "url_regex", label: t("URL regular expression") },
              ],
            },
            { name: "pattern_value", label: t("Pattern"), type: "text", required: true },
            { name: "project_id", label: t("Project"), type: "choice", placeholder: t("Default project"), options: projectOptions(data.projects) },
            { name: "priority", label: t("Priority"), type: "number", help: t("A lower number is checked first.") },
            { name: "min_duration_seconds", label: t("Minimum duration (seconds)"), type: "number" },
            { name: "billable", label: t("Billable"), type: "switch" },
          ]}
          values={{ name: "", pattern_type: "app", pattern_value: "", project_id: "", priority: "100", min_duration_seconds: "", billable: true }}
          submitLabel={t("Create")}
          onSubmit={async (values: Values) => {
            const body: Record<string, unknown> = { ...values };
            if (values.project_id === null || values.project_id === "") body.project_id = null;
            if (values.min_duration_seconds === null || values.min_duration_seconds === "") body.min_duration_seconds = null;
            if (typeof values.priority === "string" && values.priority.trim() === "") body.priority = 100;
            await api.post(`${integrationsApi}/activitywatch/rules`, body);
            await refresh();
            toast(t("Rule created"));
          }}
        />
      </Card>
      <ConfirmDelete
        open={deleting !== null}
        title={t("Delete this rule?")}
        lost={t("The rule is lost. Time entries that it already made stay.")}
        label={t("Delete")}
        onClose={() => setDeleting(null)}
        onDelete={async () => {
          if (!deleting) return;
          await api.post(`${integrationsApi}/activitywatch/rules/${deleting.id}/delete`, {});
          setDeleting(null);
          await refresh();
          toast(t("Rule deleted"));
        }}
      />
    </Stack>
  );
}
