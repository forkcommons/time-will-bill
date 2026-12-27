import { useState } from "react";
import { useParams } from "react-router";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  Badge,
  Button,
  Card,
  ConfirmDelete,
  Data,
  DateText,
  EmptyState,
  ErrorBox,
  Facts,
  Form,
  Grid,
  Hours,
  LineChart,
  LinkButton,
  Loading,
  Money,
  Num,
  PageHead,
  Progress,
  Row,
  Stack,
  StatTile,
  formatNumber,
  t,
  useLive,
  useMe,
  useToast,
  type Field,
} from "../../kit";
import { AlertLevelBadge, StatusBadge, alertTypeLabel, alertsApi, budgetsApi } from "./parts.tsx";
import type { BudgetAlert, PersonBudget, ProjectBudgetView, TaskBudget } from "./types/index.ts";

function AlertRow({ alert }: { alert: BudgetAlert }) {
  const client = useQueryClient();
  const toast = useToast();
  const [busy, setBusy] = useState(false);
  const acknowledge = async () => {
    setBusy(true);
    try {
      await api.post(`${alertsApi}/${alert.id}/acknowledge`, {});
      await client.invalidateQueries({ queryKey: ["budgets"] });
      toast(t("Alert acknowledged successfully"));
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    } finally {
      setBusy(false);
    }
  };
  return (
    <Card>
      <Stack gap="small">
        <Row between>
          <strong>{alertTypeLabel(alert.alert_type)}</strong>
          <AlertLevelBadge level={alert.alert_level} />
        </Row>
        <p>
          <Data>{alert.message}</Data>
        </p>
        <Row between>
          <span className="muted">
            {t("Created")}: <DateText value={alert.created_at} />
          </span>
          {!alert.is_acknowledged && (
            <Button small variant="primary" disabled={busy} onClick={() => void acknowledge()}>
              {t("Acknowledge")}
            </Button>
          )}
        </Row>
      </Stack>
    </Card>
  );
}

function Percent({ value }: { value: number | null | undefined }) {
  if (value === null || value === undefined) return <span className="muted">—</span>;
  return <span data-fmt="">{value}%</span>;
}

export default function BudgetDetailPage() {
  const params = useParams();
  const id = params.id ?? "";
  const me = useMe();
  const client = useQueryClient();
  const toast = useToast();
  const seePrices = me.permissions.includes("see_prices");
  const canManage = me.user.is_admin || me.permissions.includes("manage_project_costs");
  const [deleting, setDeleting] = useState<{ kind: "person" | "task"; id: number; name: string } | null>(
    null,
  );
  const query = useQuery({
    queryKey: ["budgets", "view", id],
    queryFn: () => api.get<ProjectBudgetView>(`${budgetsApi}/projects/${id}`),
    enabled: id !== "",
  });
  useLive("budget", () => void query.refetch());
  const refresh = () => client.invalidateQueries({ queryKey: ["budgets"] });
  if (!query.data) return query.error ? <ErrorBox error={query.error} retry={() => void query.refetch()} /> : <Loading />;
  const view = query.data;
  const status = view.status;

  const checkAlerts = async () => {
    try {
      const reply = await api.post<{ message: string; alerts_created: number }>(
        `${budgetsApi}/projects/${id}/check-alerts`,
        {},
      );
      await refresh();
      toast(reply.message);
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };
  const savePerson = async (values: Record<string, unknown>) => {
    const userId = String(values.user ?? "");
    if (!userId) throw new Error(t("Choose a person."));
    await api.put(`${budgetsApi}/projects/${id}/people/${userId}`, {
      budget_hours: values.budget_hours,
      ...(seePrices ? { budget_amount: values.budget_amount } : {}),
    });
    await refresh();
    toast(t("Budget saved"));
  };
  const saveTask = async (values: Record<string, unknown>) => {
    const taskId = String(values.task ?? "");
    if (!taskId) throw new Error(t("Choose a task."));
    await api.put(`${budgetsApi}/projects/${id}/tasks/${taskId}`, {
      budget_hours: values.budget_hours,
      ...(seePrices ? { budget_amount: values.budget_amount } : {}),
      threshold_percent: values.threshold_percent,
    });
    await refresh();
    toast(t("Budget saved"));
  };
  const saveSettings = async (values: Record<string, unknown>) => {
    await api.put(`${budgetsApi}/projects/${id}/settings`, {
      resets_monthly: Boolean(values.resets_monthly),
    });
    await refresh();
    toast(t("Budget saved"));
  };
  const removeBudget = async () => {
    if (!deleting) return;
    if (deleting.kind === "person") {
      await api.del(`${budgetsApi}/projects/${id}/people/${deleting.id}`);
      toast(t("Budget removed"));
    } else {
      await api.del(`${budgetsApi}/projects/${id}/tasks/${deleting.id}`);
      toast(t("Budget removed"));
    }
    await refresh();
  };

  return (
    <Stack gap="large">
      <PageHead
        title={view.project_name}
        raw
        sub={t("Budget Analysis & Forecasting")}
        back={{ to: "/budgets", label: t("Budget Alerts") }}
        actions={
          <>
            <LinkButton to={`/projects/${view.project_id}`} variant="primary">
              {t("View Project")}
            </LinkButton>
            {me.user.is_admin && (
              <Button onClick={() => void checkAlerts()}>{t("Check alerts")}</Button>
            )}
          </>
        }
      />
      {!status && (
        <Card>
          <EmptyState
            title={t("This project does not have a budget set.")}
            text={t("Set a budget in the money and hours of the project, then come back here.")}
          />
        </Card>
      )}
      {status && (
        <Grid min={11}>
          <StatTile
            tone="info"
            label={t("Total Budget")}
            value={<Money value={status.budget_amount} />}
          />
          <StatTile
            tone="warn"
            label={t("Consumed")}
            value={<Money value={status.consumed_amount} />}
            hint={<Percent value={status.consumed_percentage} />}
          />
          <StatTile
            tone={Number(status.remaining_amount ?? 0) >= 0 ? "good" : "bad"}
            label={Number(status.remaining_amount ?? 0) >= 0 ? t("Remaining") : t("Over Budget")}
            value={<Money value={Math.abs(Number(status.remaining_amount ?? 0))} />}
          />
          <StatTile label={t("Status")} value={<StatusBadge status={status.status} />} />
        </Grid>
      )}
      {status && status.budget_hours !== null && (
        <Card title={t("Hours Budget")}>
          <Stack>
            <Row between>
              <span>
                <Hours hours={status.consumed_hours} /> / <Hours hours={status.budget_hours} />
              </span>
              <Percent value={status.hours_percentage} />
            </Row>
            <Progress
              value={Number(status.hours_percentage ?? 0)}
              label={t("Hours used")}
              tone={status.hours_status === "over_budget" || status.hours_status === "critical" ? "bad" : status.hours_status === "warning" ? "warn" : "good"}
            />
            <Facts
              items={[
                [t("Remaining Hours"), <Hours hours={status.remaining_hours} />],
                [t("Status"), status.hours_status ? <StatusBadge status={status.hours_status} /> : <span className="muted">—</span>],
              ]}
            />
          </Stack>
        </Card>
      )}
      {view.alerts.length > 0 && (
        <Stack>
          <h2>{t("Active Alerts")}</h2>
          {view.alerts.map((alert) => (
            <AlertRow key={alert.id} alert={alert} />
          ))}
        </Stack>
      )}
      <Grid min={18}>
        <Card title={t("Burn Rate Analysis")}>
          <Stack>
            <Facts
              items={[
                [t("Daily Burn Rate"), <Money value={view.burn_rate.daily_burn_rate} />],
                [t("Weekly Burn Rate"), <Money value={view.burn_rate.weekly_burn_rate} />],
                [t("Monthly Burn Rate"), <Money value={view.burn_rate.monthly_burn_rate} />],
                [t("Period Total"), <Money value={view.burn_rate.period_total} />],
                [t("Based on last {days} days", { days: view.burn_rate.period_days }), <DateText value={view.burn_rate.end_date} />],
              ]}
            />
          </Stack>
        </Card>
        <Card title={t("Completion Estimate")}>
          {!view.completion_estimate && <p className="muted">{t("No completion estimate available")}</p>}
          {view.completion_estimate && (
            <Stack>
              {view.completion_estimate.estimated_completion_date ? (
                <>
                  <Facts
                    items={[
                      [t("Estimated Completion Date"), <DateText value={view.completion_estimate.estimated_completion_date} />],
                      [t("Days Remaining"), <Num value={view.completion_estimate.days_remaining ?? 0} />],
                    ]}
                  />
                  <p>
                    <Badge
                      tone={
                        view.completion_estimate.confidence === "high"
                          ? "good"
                          : view.completion_estimate.confidence === "medium"
                            ? "warn"
                            : "neutral"
                      }
                    >
                      {view.completion_estimate.confidence}
                    </Badge>
                  </p>
                  <p className="muted">
                    <Data>{view.completion_estimate.message}</Data>
                  </p>
                </>
              ) : (
                <p>
                  <Data>{view.completion_estimate.message}</Data>
                </p>
              )}
            </Stack>
          )}
        </Card>
      </Grid>
      <Card title={t("Cost Trend Analysis")}>
        {view.cost_trends.periods.length === 0 ? (
          <p className="muted">{t("No cost data yet")}</p>
        ) : (
          <Stack>
            <Row>
              <Badge tone={view.cost_trends.trend_direction === "increasing" ? "bad" : view.cost_trends.trend_direction === "decreasing" ? "good" : "neutral"}>
                {t("Trend")}: {view.cost_trends.trend_direction}
              </Badge>
              <Badge tone="info">
                {t("Average")}: <Money value={view.cost_trends.average_cost_per_period} />
              </Badge>
              <Badge tone="neutral">
                {t("Change")}: <Percent value={view.cost_trends.trend_percentage} />
              </Badge>
            </Row>
            {seePrices && (
              <LineChart
                label={t("Cost Trend Analysis")}
                categories={view.cost_trends.periods.map((p) => p.period)}
                series={[
                  {
                    name: t("Cost"),
                    values: view.cost_trends.periods.map((p) => Number(p.cost ?? 0)),
                  },
                ]}
                format={(v) => formatNumber(v, 2)}
              />
            )}
          </Stack>
        )}
      </Card>
      <Card title={t("Resource Allocation")}>
        {view.resource_allocation.users.length === 0 ? (
          <p className="muted">{t("No time entries in the last 30 days")}</p>
        ) : (
          <Stack>
            <Grid min={11}>
              <StatTile label={t("Total Hours")} value={<Hours hours={view.resource_allocation.total_hours} />} />
              <StatTile label={t("Total Cost")} value={<Money value={view.resource_allocation.total_cost} />} />
              <StatTile label={t("Hourly Rate")} value={<Money value={view.resource_allocation.hourly_rate} />} />
            </Grid>
            <div className="table-wrap">
              <table className="cards">
                <thead>
                  <tr>
                    <th scope="col">{t("Team Member")}</th>
                    <th scope="col" className="end">{t("Hours")}</th>
                    <th scope="col" className="end">{t("Cost")}</th>
                    <th scope="col">{t("Hours %")}</th>
                    <th scope="col">{t("Cost %")}</th>
                    <th scope="col" className="end">{t("Entries")}</th>
                  </tr>
                </thead>
                <tbody>
                  {view.resource_allocation.users.map((user) => (
                    <tr key={user.user_id}>
                      <td data-label={t("Team Member")}><Data>{user.username}</Data></td>
                      <td data-label={t("Hours")} className="end"><Hours hours={user.hours} /></td>
                      <td data-label={t("Cost")} className="end"><Money value={user.cost} /></td>
                      <td data-label={t("Hours %")}><Progress value={Number(user.hours_percentage ?? 0)} label={t("Hours %")} /></td>
                      <td data-label={t("Cost %")}><Percent value={user.cost_percentage} /></td>
                      <td data-label={t("Entries")} className="end"><Num value={user.entry_count} /></td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </Stack>
        )}
      </Card>
      <Card title={t("Budget per Person")}>
        <Stack>
          {view.people.length === 0 ? (
            <p className="muted">{t("No budgets for people yet")}</p>
          ) : (
            <div className="table-wrap">
              <table className="cards">
                <thead>
                  <tr>
                    <th scope="col">{t("Person")}</th>
                    <th scope="col" className="end">{t("Budget Hours")}</th>
                    <th scope="col" className="end">{t("Budget")}</th>
                    <th scope="col" className="end">{t("Consumed")}</th>
                    <th scope="col">{t("Progress")}</th>
                    <th scope="col">{t("Status")}</th>
                    {canManage && <th scope="col">{t("Actions")}</th>}
                  </tr>
                </thead>
                <tbody>
                  {view.people.map((row: PersonBudget) => (
                    <tr key={row.id}>
                      <td data-label={t("Person")}><Data>{row.name}</Data></td>
                      <td data-label={t("Budget Hours")} className="end">
                        {row.budget_hours !== null ? <Hours hours={row.budget_hours} /> : <span className="muted">—</span>}
                      </td>
                      <td data-label={t("Budget")} className="end"><Money value={row.budget_amount} /></td>
                      <td data-label={t("Consumed")} className="end">
                        <Money value={row.consumed_amount} />
                        {row.consumed_hours > 0 && (
                          <span className="muted">
                            {" · "}
                            <Hours hours={row.consumed_hours} />
                          </span>
                        )}
                      </td>
                      <td data-label={t("Progress")}><Percent value={row.amount_percentage ?? row.hours_percentage} /></td>
                      <td data-label={t("Status")}><StatusBadge status={row.status} /></td>
                      {canManage && (
                        <td data-label={t("Actions")}>
                          <Button
                            small
                            variant="danger"
                            onClick={() => setDeleting({ kind: "person", id: row.user_id, name: row.name })}
                          >
                            {t("Remove")}
                          </Button>
                        </td>
                      )}
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
          {canManage && (
            <Form
              fields={[
                {
                  name: "user",
                  label: t("Person"),
                  type: "choice",
                  required: true,
                  options: view.choices.users.map((u) => ({ value: String(u.id), label: u.name })),
                },
                { name: "budget_hours", label: t("Budget Hours"), type: "hours" },
                ...(seePrices ? [{ name: "budget_amount", label: t("Budget"), type: "money" } as Field] : []),
              ]}
              values={{ user: "", budget_hours: "", budget_amount: "" }}
              submitLabel={t("Save person budget")}
              noGuard
              onSubmit={savePerson}
            />
          )}
        </Stack>
      </Card>
      <Card title={t("Budget per Task")}>
        <Stack>
          {view.tasks.length === 0 ? (
            <p className="muted">{t("No budgets for tasks yet")}</p>
          ) : (
            <div className="table-wrap">
              <table className="cards">
                <thead>
                  <tr>
                    <th scope="col">{t("Task")}</th>
                    <th scope="col" className="end">{t("Budget Hours")}</th>
                    <th scope="col" className="end">{t("Budget")}</th>
                    <th scope="col" className="end">{t("Consumed")}</th>
                    <th scope="col">{t("Progress")}</th>
                    <th scope="col">{t("Status")}</th>
                    {canManage && <th scope="col">{t("Actions")}</th>}
                  </tr>
                </thead>
                <tbody>
                  {view.tasks.map((row: TaskBudget) => (
                    <tr key={row.id}>
                      <td data-label={t("Task")}><Data>{row.task_name}</Data></td>
                      <td data-label={t("Budget Hours")} className="end">
                        {row.budget_hours !== null ? <Hours hours={row.budget_hours} /> : <span className="muted">—</span>}
                      </td>
                      <td data-label={t("Budget")} className="end"><Money value={row.budget_amount} /></td>
                      <td data-label={t("Consumed")} className="end">
                        <Money value={row.consumed_amount} />
                        {row.consumed_hours > 0 && (
                          <span className="muted">
                            {" · "}
                            <Hours hours={row.consumed_hours} />
                          </span>
                        )}
                      </td>
                      <td data-label={t("Progress")}><Percent value={row.amount_percentage ?? row.hours_percentage} /></td>
                      <td data-label={t("Status")}><StatusBadge status={row.status} /></td>
                      {canManage && (
                        <td data-label={t("Actions")}>
                          <Button
                            small
                            variant="danger"
                            onClick={() => setDeleting({ kind: "task", id: row.task_id, name: row.task_name })}
                          >
                            {t("Remove")}
                          </Button>
                        </td>
                      )}
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
          {canManage && (
            <Form
              fields={[
                {
                  name: "task",
                  label: t("Task"),
                  type: "choice",
                  required: true,
                  options: view.choices.tasks.map((task) => ({ value: String(task.id), label: task.name })),
                },
                { name: "budget_hours", label: t("Budget Hours"), type: "hours" },
                ...(seePrices ? [{ name: "budget_amount", label: t("Budget"), type: "money" } as Field] : []),
                { name: "threshold_percent", label: t("Alert threshold percent"), type: "number", help: t("Warn at this percentage of the budget.") },
              ]}
              values={{ task: "", budget_hours: "", budget_amount: "", threshold_percent: String(view.status?.threshold_percent ?? 80) }}
              submitLabel={t("Save task budget")}
              noGuard
              onSubmit={saveTask}
            />
          )}
        </Stack>
      </Card>
      {canManage && (
        <Card title={t("Monthly Reset")}>
          <Form
            fields={[
              {
                name: "resets_monthly",
                label: t("Start the budget again each month"),
                type: "switch",
                help: t("When this is on, only the hours and costs of the current month count."),
              },
            ]}
            values={{ resets_monthly: view.resets_monthly }}
            submitLabel={t("Save")}
            noGuard
            onSubmit={saveSettings}
          />
        </Card>
      )}
      <ConfirmDelete
        open={deleting !== null}
        title={t("Remove Budget")}
        lost={t("Are you sure you want to remove this budget? Its alerts and history stay.")}
        onClose={() => setDeleting(null)}
        onDelete={removeBudget}
      />
    </Stack>
  );
}
