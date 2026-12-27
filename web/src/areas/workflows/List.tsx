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
  LinkButton,
  Loading,
  Num,
  PageHead,
  Stack,
  t,
  useToast,
} from "../../kit";
import { lastRunOf, latestByRule, triggerLabel, V1, WORKFLOWS } from "./parts.tsx";
import type { Execution, Rule } from "./types/index.ts";

export default function WorkflowList() {
  const client = useQueryClient();
  const toast = useToast();
  const [deleting, setDeleting] = useState<Rule | null>(null);
  const rules = useQuery({
    queryKey: ["workflows", "list"],
    queryFn: () => api.get<{ workflows: Rule[] }>(WORKFLOWS),
  });
  const runs = useQuery({
    queryKey: ["workflows", "executions", "recent"],
    queryFn: () => api.get<{ executions: Execution[] }>(`${V1}/executions`, { limit: 200 }),
  });
  const refresh = async () => {
    await client.invalidateQueries({ queryKey: ["workflows"] });
  };
  const toggle = async (rule: Rule) => {
    try {
      await api.post(`${V1}/${rule.id}/toggle`, {});
      await refresh();
      toast(rule.enabled ? t("Workflow disabled") : t("Workflow enabled"));
    } catch (error) {
      toast(error instanceof Error ? error.message : t("Something went wrong. Please try again."), { tone: "bad" });
    }
  };
  const remove = async () => {
    if (!deleting) return;
    await api.del(`${WORKFLOWS}/${deleting.id}`);
    await refresh();
    toast(t("Workflow deleted successfully"));
  };

  const list = rules.data?.workflows ?? [];
  const byRule = latestByRule(runs.data?.executions ?? []);
  return (
    <Stack gap="large">
      <PageHead
        title={t("Workflow Automation")}
        sub={t("Automate actions when tasks, time entries, or invoices change")}
        actions={
          <>
            <LinkButton to="/workflows/templates">{t("From Template")}</LinkButton>
            <LinkButton to="/workflows/new" variant="primary">
              {t("New Workflow")}
            </LinkButton>
          </>
        }
      />
      <ErrorBox error={rules.error ?? runs.error} retry={() => void rules.refetch()} />
      {rules.isPending ? (
        <Loading />
      ) : list.length === 0 ? (
        <EmptyState title={t("No workflows yet")} text={t("Create automation rules or start from a template.")}>
          <LinkButton to="/workflows/new" variant="primary">
            {t("Create Workflow")}
          </LinkButton>
          <LinkButton to="/workflows/templates">{t("From Template")}</LinkButton>
        </EmptyState>
      ) : (
        <Card>
          <div className="table-wrap">
            <table className="cards">
              <thead>
                <tr>
                  <th scope="col">{t("Name")}</th>
                  <th scope="col">{t("Trigger")}</th>
                  <th scope="col" className="end">
                    {t("Priority")}
                  </th>
                  <th scope="col">{t("Status")}</th>
                  <th scope="col">{t("Executions")}</th>
                  <th scope="col" className="end">
                    {t("Actions")}
                  </th>
                </tr>
              </thead>
              <tbody>
                {list.map((rule) => {
                  const last = lastRunOf(rule, byRule);
                  const trigger = triggerLabel(rule.trigger_type);
                  return (
                    <tr key={rule.id}>
                      <td data-label={t("Name")}>
                        <div>
                          <LinkButton to={`/workflows/${rule.id}`} small>
                            {rule.name}
                          </LinkButton>
                        </div>
                        {rule.description && (
                          <div className="muted">
                            <Data>{rule.description}</Data>
                          </div>
                        )}
                      </td>
                      <td data-label={t("Trigger")}>{trigger ?? <Data>{rule.trigger_type}</Data>}</td>
                      <td data-label={t("Priority")} className="end">
                        <Num value={rule.priority} />
                      </td>
                      <td data-label={t("Status")}>
                        <Badge tone={rule.enabled ? "good" : "neutral"}>{rule.enabled ? t("Enabled") : t("Disabled")}</Badge>
                      </td>
                      <td data-label={t("Executions")}>
                        <span className="row">
                          <Num value={rule.execution_count} />
                          {last && (
                            <Badge tone={last.success ? "good" : "bad"}>
                              {last.success ? t("OK") : t("Failed")}
                            </Badge>
                          )}
                        </span>
                      </td>
                      <td data-label={t("Actions")} className="end">
                        <div className="row end">
                          <LinkButton to={`/workflows/${rule.id}/builder`} small>
                            {t("Visual Builder")}
                          </LinkButton>
                          <LinkButton to={`/workflows/${rule.id}/edit`} small>
                            {t("Edit")}
                          </LinkButton>
                          <Button small onClick={() => void toggle(rule)}>
                            {rule.enabled ? t("Disable") : t("Enable")}
                          </Button>
                          <Button small variant="danger" onClick={() => setDeleting(rule)}>
                            {t("Delete")}
                          </Button>
                        </div>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        </Card>
      )}
      <ConfirmDelete
        open={deleting !== null}
        title={t("Delete Workflow")}
        lost={t("Delete this workflow? The rule and its run history are lost.")}
        label={t("Delete")}
        onClose={() => setDeleting(null)}
        onDelete={remove}
      />
    </Stack>
  );
}
