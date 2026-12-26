import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  Button,
  Card,
  Data,
  DateText,
  EmptyState,
  ErrorBox,
  Grid,
  LinkButton,
  Loading,
  Money,
  Num,
  PageHead,
  Progress,
  Row,
  Stack,
  StatTile,
  t,
  useLive,
  useToast,
} from "../../kit";
import { AlertLevelBadge, StatusBadge, alertsApi, budgetsApi } from "./parts.tsx";
import type { BudgetAlert, BudgetStatus, BudgetSummary } from "./types/index.ts";

interface AlertList {
  alerts: BudgetAlert[];
  count: number;
}

function AlertCard({ alert }: { alert: BudgetAlert }) {
  const client = useQueryClient();
  const toast = useToast();
  const acknowledge = async () => {
    try {
      await api.post(`${alertsApi}/${alert.id}/acknowledge`, {});
      await client.invalidateQueries({ queryKey: ["budgets"] });
      toast(t("Alert acknowledged successfully"));
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };
  return (
    <Card>
      <Stack gap="small">
        <Row between>
          <strong>
            <Data>{alert.project_name ?? t("Project")}</Data>
          </strong>
          <AlertLevelBadge level={alert.alert_level} />
        </Row>
        <p>
          <Data>{alert.message}</Data>
        </p>
        <Row between>
          <span className="muted">
            {t("Created")}: <DateText value={alert.created_at} />
          </span>
          <Row>
            <LinkButton to={`/budgets/${alert.project_id}`} small>
              {t("View")}
            </LinkButton>
            <Button small variant="primary" onClick={() => void acknowledge()}>
              {t("Acknowledge")}
            </Button>
          </Row>
        </Row>
      </Stack>
    </Card>
  );
}

export default function BudgetsPage() {
  const summary = useQuery({
    queryKey: ["budgets", "summary"],
    queryFn: () => api.get<BudgetSummary>(`${budgetsApi}/summary`),
  });
  const alerts = useQuery({
    queryKey: ["budgets", "alerts"],
    queryFn: () => api.get<AlertList>(alertsApi),
  });
  useLive("budget", () => {
    void summary.refetch();
    void alerts.refetch();
  });
  const refresh = () => {
    void summary.refetch();
    void alerts.refetch();
  };
  const s = summary.data;
  const list = alerts.data?.alerts ?? [];
  const warningAlerts = list.filter((a) => a.alert_level === "warning").length;
  const projects: BudgetStatus[] = s?.projects ?? [];

  return (
    <Stack gap="large">
      <PageHead
        title={t("Budget Alerts & Forecasting")}
        sub={t("Monitor project budgets and forecast completion")}
        actions={
          <Button variant="primary" onClick={refresh}>
            {t("Refresh")}
          </Button>
        }
      />
      <ErrorBox error={summary.error ?? alerts.error} retry={refresh} />
      {summary.isPending && <Loading />}
      {s && (
        <Grid min={11}>
          <StatTile
            tone="warn"
            label={t("Unacknowledged Alerts")}
            value={<Num value={s.alert_stats.unacknowledged_alerts} />}
          />
          <StatTile
            tone="bad"
            label={t("Critical Alerts")}
            value={<Num value={s.alert_stats.critical_alerts} />}
          />
          <StatTile
            tone="info"
            label={t("Projects with Budgets")}
            value={<Num value={s.total_projects} />}
          />
          <StatTile tone="warn" label={t("Warning Alerts")} value={<Num value={warningAlerts} />} />
        </Grid>
      )}
      {list.length > 0 && (
        <Stack>
          <h2>{t("Active Alerts")}</h2>
          {list.map((alert) => (
            <AlertCard key={alert.id} alert={alert} />
          ))}
        </Stack>
      )}
      <Card title={t("Project Budget Status")}>
        {projects.length === 0 && summary.data ? (
          <EmptyState
            title={t("No projects with budgets found")}
            text={t("Set a budget on a project to see it here.")}
          >
            <LinkButton to="/projects" variant="primary">
              {t("Projects")}
            </LinkButton>
          </EmptyState>
        ) : (
          <div className="table-wrap">
            <table className="cards">
              <thead>
                <tr>
                  <th scope="col">{t("Project")}</th>
                  <th scope="col" className="end">
                    {t("Budget")}
                  </th>
                  <th scope="col" className="end">
                    {t("Consumed")}
                  </th>
                  <th scope="col" className="end">
                    {t("Remaining")}
                  </th>
                  <th scope="col">{t("Progress")}</th>
                  <th scope="col">{t("Status")}</th>
                  <th scope="col">{t("Actions")}</th>
                </tr>
              </thead>
              <tbody>
                {projects.map((project) => (
                  <tr key={project.project_id}>
                    <td data-label={t("Project")}>
                      <strong>
                        <Data>{project.project_name}</Data>
                      </strong>
                    </td>
                    <td data-label={t("Budget")} className="end">
                      <Money value={project.budget_amount} />
                    </td>
                    <td data-label={t("Consumed")} className="end">
                      <Money value={project.consumed_amount} />
                    </td>
                    <td data-label={t("Remaining")} className="end">
                      <Money value={project.remaining_amount} />
                    </td>
                    <td data-label={t("Progress")}>
                      <Row>
                        <Progress
                          value={Number(project.consumed_percentage ?? 0)}
                          tone={Number(project.consumed_percentage ?? 0) >= 100 ? "bad" : Number(project.consumed_percentage ?? 0) >= Number(project.threshold_percent ?? 80) ? "warn" : "good"}
                          label={t("Progress")}
                        />
                        <span data-fmt="">{Number(project.consumed_percentage ?? 0)}%</span>
                      </Row>
                    </td>
                    <td data-label={t("Status")}>
                      <StatusBadge status={project.status} />
                    </td>
                    <td data-label={t("Actions")}>
                      <LinkButton to={`/budgets/${project.project_id}`} small>
                        {t("Details")}
                      </LinkButton>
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
