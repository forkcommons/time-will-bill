import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useParams } from "react-router";
import {
  api,
  Badge,
  Button,
  Card,
  Data,
  DateText,
  ErrorBox,
  Facts,
  LinkButton,
  Loading,
  Num,
  PageHead,
  Stack,
  t,
  useToast,
} from "../../kit";
import {
  actionLabel,
  actionSummary,
  asObjects,
  conditionText,
  pretty,
  testMessage,
  triggerLabel,
  V1,
  WORKFLOWS,
} from "./parts.tsx";
import type { Execution, Rule } from "./types/index.ts";

interface TestResult {
  success: boolean;
  message: string;
  execution_time_ms: number | null;
  results: { action: { type?: string }; success: boolean; error?: string }[];
  executed?: boolean;
}

export default function WorkflowView() {
  const { id = "" } = useParams();
  const client = useQueryClient();
  const toast = useToast();
  const [testing, setTesting] = useState(false);
  const [test, setTest] = useState<TestResult | null>(null);
  const [testError, setTestError] = useState<unknown>(null);
  const ruleQuery = useQuery({
    queryKey: ["workflows", "one", id],
    queryFn: () => api.get<{ workflow: Rule }>(`${WORKFLOWS}/${encodeURIComponent(id)}`),
  });
  const history = useQuery({
    queryKey: ["workflows", "executions", id],
    queryFn: () => api.get<{ executions: Execution[] }>(`${V1}/executions`, { rule_id: id, limit: 50 }),
  });
  const rule = ruleQuery.data?.workflow;
  if (!rule) {
    return ruleQuery.error ? (
      <ErrorBox error={ruleQuery.error} retry={() => void ruleQuery.refetch()} />
    ) : (
      <Loading />
    );
  }
  const conditions = asObjects(rule.trigger_conditions);
  const actions = asObjects(rule.actions);
  const trigger = triggerLabel(rule.trigger_type);
  const runTest = async () => {
    setTesting(true);
    setTestError(null);
    try {
      const reply = await api.post<TestResult>(`${WORKFLOWS}/${rule.id}/test`, {});
      setTest(reply);
      await client.invalidateQueries({ queryKey: ["workflows"] });
      toast(reply.success ? t("Workflow executed successfully") : t("Workflow execution failed"), {
        tone: reply.success ? "good" : "bad",
      });
    } catch (error) {
      setTestError(error);
    } finally {
      setTesting(false);
    }
  };
  return (
    <Stack gap="large">
      <PageHead
        title={rule.name}
        raw
        sub={rule.description ? <Data>{rule.description}</Data> : undefined}
        back={{ to: "/workflows", label: t("Workflows") }}
        actions={
          <>
            <LinkButton to={`/workflows/${rule.id}/builder`}>{t("Visual Builder")}</LinkButton>
            <LinkButton to={`/workflows/${rule.id}/edit`} variant="primary">
              {t("Edit")}
            </LinkButton>
          </>
        }
      />
      <div className="grid">
        <Card title={t("Configuration")}>
          <Facts
            items={[
              [t("Trigger"), trigger ?? <Data>{rule.trigger_type}</Data>],
              [t("Priority"), <Num value={rule.priority} />],
              [
                t("Status"),
                <Badge tone={rule.enabled ? "good" : "neutral"}>{rule.enabled ? t("Enabled") : t("Disabled")}</Badge>,
              ],
              [t("Executions"), <Num value={rule.execution_count} />],
              [t("Last executed"), <DateText value={rule.last_executed_at} />],
            ]}
          />
        </Card>
        <Card
          title={t("Conditions & Actions")}
          actions={
            <Button small onClick={() => void runTest()} disabled={testing}>
              {testing ? t("Testing…") : t("Test Workflow")}
            </Button>
          }
        >
          <Stack>
            <div>
              <h3>{t("Conditions")}</h3>
              {conditions.length === 0 ? (
                <p className="muted">{t("Runs on every matching trigger")}</p>
              ) : (
                <ul>
                  {conditions.map((condition, index) => (
                    <li key={index}>
                      <Data>{conditionText(condition)}</Data>
                    </li>
                  ))}
                </ul>
              )}
            </div>
            <div>
              <h3>{t("Actions")}</h3>
              {actions.length === 0 ? (
                <p className="muted">{t("No actions")}</p>
              ) : (
                <ul>
                  {actions.map((action, index) => {
                    const type = typeof action.type === "string" ? action.type : "";
                    const summary = actionSummary(action);
                    return (
                      <li key={index}>
                        <strong>{actionLabel(type) ?? <Data>{type}</Data>}</strong>
                        {summary && (
                          <>
                            {" "}
                            <span className="muted">
                              <Data>{summary}</Data>
                            </span>
                          </>
                        )}
                      </li>
                    );
                  })}
                </ul>
              )}
            </div>
            <details>
              <summary>{t("Show the raw conditions and actions")}</summary>
              <pre data-raw style={{ overflowX: "auto", margin: 0 }}>
                {pretty({ trigger_conditions: rule.trigger_conditions, actions: rule.actions })}
              </pre>
            </details>
            {test && (
              <div role="status">
                <p>
                  <Badge tone={test.success ? "good" : "bad"}>{test.success ? t("Success") : t("Failed")}</Badge>{" "}
                  {testMessage(test.message) ?? <Data>{test.message}</Data>}
                </p>
                {test.results.length > 0 && (
                  <ul>
                    {test.results.map((result, index) => {
                      const type = result.action.type ?? "";
                      return (
                        <li key={index}>
                          {actionLabel(type) ?? <Data>{type}</Data>}{" "}
                          <Badge tone={result.success ? "good" : "bad"}>
                            {result.success ? t("Success") : t("Failed")}
                          </Badge>
                          {result.error && <Data>{` — ${result.error}`}</Data>}
                        </li>
                      );
                    })}
                  </ul>
                )}
              </div>
            )}
            <ErrorBox error={testError} />
          </Stack>
        </Card>
      </div>
      <Card title={t("Execution History")} id="executions">
        <ErrorBox error={history.error} retry={() => void history.refetch()} />
        {history.isPending ? (
          <Loading />
        ) : (history.data?.executions.length ?? 0) === 0 ? (
          <p className="muted">{t("No executions yet.")}</p>
        ) : (
          <div className="table-wrap">
            <table className="cards">
              <thead>
                <tr>
                  <th scope="col">{t("Time")}</th>
                  <th scope="col">{t("Result")}</th>
                  <th scope="col" className="end">
                    {t("Duration")}
                  </th>
                </tr>
              </thead>
              <tbody>
                {history.data!.executions.map((run) => (
                  <tr key={run.id}>
                    <td data-label={t("Time")}>
                      <DateText value={run.executed_at} />
                    </td>
                    <td data-label={t("Result")}>
                      {run.success ? (
                        <Badge tone="good">{t("Success")}</Badge>
                      ) : (
                        <>
                          <Badge tone="bad">{t("Failed")}</Badge>{" "}
                          {run.error_message && <Data>{run.error_message}</Data>}
                        </>
                      )}
                    </td>
                    <td data-label={t("Duration")} className="end">
                      {run.execution_time_ms === null ? "—" : t("{ms} ms", { ms: run.execution_time_ms })}
                    </td>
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
