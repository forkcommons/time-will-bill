import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useParams } from "react-router";
import {
  api,
  Badge,
  BarChart,
  Button,
  Card,
  Data,
  DateText,
  ErrorBox,
  Grid,
  Hours,
  Loading,
  Money,
  PageHead,
  Progress,
  Row,
  Stack,
  StatTile,
  t,
  formatNumber,
  type Tone,
} from "../../kit";
import type { AiInsights, ForecastPayload } from "./types/index.ts";

function trendLabel(trend: string): string {
  if (trend === "increasing") return t("Increasing");
  if (trend === "decreasing") return t("Decreasing");
  return t("Stable");
}

function riskLabel(risk: string): string {
  if (risk === "on_track") return t("On track");
  if (risk === "at_risk") return t("At risk");
  if (risk === "overdue") return t("Overdue");
  return t("No data");
}

function riskTone(risk: string): Tone {
  if (risk === "on_track") return "good";
  if (risk === "at_risk") return "warn";
  if (risk === "overdue") return "bad";
  return "neutral";
}

function aiErrorText(code: string | null): string {
  if (code === "ai_disabled" || code === "ai_not_configured" || code === "ai_missing_api_key") {
    return t("AI insights require the AI helper to be configured in Settings.");
  }
  return t("Could not load AI insights. Try again later.");
}

function AiPanel({ ai }: { ai: AiInsights }) {
  if (!ai.ok) {
    return <p className="muted">{aiErrorText(ai.error_code)}</p>;
  }
  return (
    <Stack>
      {ai.narrative && (
        <p>
          <Data>{ai.narrative}</Data>
        </p>
      )}
      {ai.risks.length > 0 && (
        <div>
          <h3>{t("Risks")}</h3>
          <ul>
            {ai.risks.map((risk, index) => (
              <li key={index}>
                <Data>{risk}</Data>
              </li>
            ))}
          </ul>
        </div>
      )}
      {ai.recommendations.length > 0 && (
        <div>
          <h3>{t("Recommendations")}</h3>
          <ul>
            {ai.recommendations.map((item, index) => (
              <li key={index}>
                <Data>{item}</Data>
              </li>
            ))}
          </ul>
        </div>
      )}
    </Stack>
  );
}

export default function ForecastPage() {
  const { id = "" } = useParams();
  const url = `/api/v1/projects/${encodeURIComponent(id)}/forecast`;
  const [refresh, setRefresh] = useState(0);
  const [ai, setAi] = useState<{ open: boolean; loading: boolean; data?: AiInsights; error?: unknown }>({
    open: false,
    loading: false,
  });
  const query = useQuery({
    queryKey: ["planning", "forecast", id, refresh],
    queryFn: () => api.get<ForecastPayload>(url, { refresh: refresh > 0 ? "true" : undefined }),
  });
  const loadAi = async () => {
    setAi((old) => ({ ...old, open: true, loading: true, error: undefined }));
    try {
      const payload = await api.get<ForecastPayload>(url, { ai: "true", refresh: "true" });
      setAi({ open: true, loading: false, data: payload.ai });
    } catch (error) {
      setAi({ open: true, loading: false, error });
    }
  };
  if (!query.data) {
    return (
      <Stack gap="large">
        <PageHead title={t("Project forecast")} back={{ to: `/projects/${id}`, label: t("Project") }} />
        {query.error ? <ErrorBox error={query.error} retry={() => void query.refetch()} /> : <Loading />}
      </Stack>
    );
  }
  const payload = query.data;
  const f = payload.forecast;
  const hasRecentHours = f.daily_hours.some((day) => Number(day.hours) > 0);
  const eta =
    f.budget_hours > 0 && Number(f.hours_remaining) <= 0
      ? t("Complete")
      : f.days_to_completion !== null
        ? t("{count} days to completion", { count: f.days_to_completion })
        : t("Insufficient data");
  const remaining =
    f.budget_amount === null ? (
      <span className="muted">—</span>
    ) : Number(f.budget_amount) === 0 ? (
      t("No budget set")
    ) : (
      <Money value={f.budget_amount_remaining} />
    );
  return (
    <Stack gap="large">
      <PageHead
        title={t("Project forecast")}
        sub={<Data>{payload.project_name}</Data>}
        back={{ to: `/projects/${payload.project_id}`, label: t("Project") }}
        actions={
          <>
            {payload.ai_enabled && (
              <Button variant="primary" onClick={() => void loadAi()} disabled={ai.loading}>
                {t("AI insights")}
              </Button>
            )}
            <Button onClick={() => setRefresh((value) => value + 1)}>{t("Refresh forecast")}</Button>
          </>
        }
      />
      <ErrorBox error={query.error} retry={() => void query.refetch()} />
      <Card title={t("Project forecast")}>
        <Stack gap="large">
          <div>
            <Row between>
              <span className="muted">{t("Hours progress")}</span>
              <span>
                <Hours hours={f.total_logged_hours} />
                {Number(f.budget_hours) > 0 && (
                  <>
                    {" / "}
                    <Hours hours={f.budget_hours} />
                  </>
                )}
              </span>
            </Row>
            <Progress
              value={Number(f.budget_used_percent)}
              label={t("Hours progress")}
              tone={f.at_risk ? "bad" : "info"}
            />
            <Row>
              {Number(f.budget_hours) > 0 && (
                <Badge tone={f.at_risk ? "bad" : "info"}>{t("{percent}% budget used", { percent: f.budget_used_percent })}</Badge>
              )}
              <Badge tone="info">{eta}</Badge>
              <Badge tone={riskTone(f.deadline_risk)}>{riskLabel(f.deadline_risk)}</Badge>
            </Row>
          </div>
          <Grid min={12}>
            <StatTile
              label={t("Velocity")}
              value={<Hours hours={f.velocity_hours_per_day} />}
              hint={t("Burn rate: {trend}", { trend: trendLabel(f.burn_rate_trend) })}
            />
            <StatTile
              label={t("Projected completion")}
              value={f.projected_completion_date ? <DateText value={f.projected_completion_date} /> : t("Insufficient data")}
              hint={
                f.projected_completion_date && f.days_to_completion !== null
                  ? t("{count} days from today", { count: f.days_to_completion })
                  : undefined
              }
            />
            <StatTile
              label={t("Budget remaining")}
              value={remaining}
              hint={
                f.budget_amount !== null && Number(f.budget_amount) > 0
                  ? f.at_risk
                    ? t("Approaching budget limit")
                    : t("{percent}% used", { percent: f.budget_used_percent })
                  : undefined
              }
            />
            <StatTile
              label={t("Tasks")}
              value={t("{done}/{total} done", { done: f.completed_tasks, total: f.total_tasks })}
              hint={
                f.overdue_tasks > 0
                  ? t("{count} overdue", { count: f.overdue_tasks })
                  : t("{percent}% complete", { percent: f.task_completion_percent })
              }
            />
          </Grid>
          <div>
            <h3>{t("Daily hours in the last 14 days")}</h3>
            {hasRecentHours ? (
              <BarChart
                label={t("Daily hours in the last 14 days")}
                categories={f.daily_hours.map((day) => day.date.slice(5))}
                series={[{ name: t("Logged hours"), values: f.daily_hours.map((day) => Number(day.hours)) }]}
                format={(value) => t("{hours} h", { hours: formatNumber(value, 2) })}
              />
            ) : (
              <p className="muted">{t("No entries in the last 14 days")}</p>
            )}
          </div>
          {ai.open && (
            <div>
              <h3>{t("AI insights")}</h3>
              {ai.loading && <Loading />}
              {ai.error !== undefined && <ErrorBox error={ai.error} retry={() => void loadAi()} />}
              {!ai.loading && ai.error === undefined && ai.data && <AiPanel ai={ai.data} />}
            </div>
          )}
        </Stack>
      </Card>
    </Stack>
  );
}
