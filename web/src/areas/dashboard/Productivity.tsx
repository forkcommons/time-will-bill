// My productivity: personal time patterns, focus, streaks, project mix and a heatmap.
import { useQuery } from "@tanstack/react-query";
import {
  api,
  Badge,
  BarChart,
  Button,
  Card,
  Data,
  ErrorBox,
  Facts,
  HelpBox,
  Grid,
  HeatMap,
  Hours,
  Loading,
  Num,
  PageHead,
  PieChart,
  Progress,
  Row,
  Stack,
  StatTile,
  t,
  useMe,
} from "../../kit";
import { shortDate } from "./parts.tsx";

interface DailyBreakdown {
  date: string;
  hours: number;
  billable_hours: number;
  entry_count: number;
  goal_hours: number;
}

interface ProjectColor {
  id: number;
  name: string;
  color: string;
}

interface DayProjectMap {
  dates: string[];
  projects: ProjectColor[];
  hours_by_day_project: Record<string, Record<string, number>>;
}

interface Streak {
  current_streak: number;
  longest_streak: number;
  tracked_days_this_month: number;
  total_days_this_month: number;
}

interface FocusStats {
  avg_session_length_minutes: number;
  longest_session_hours: number;
  entries_per_day: number;
  most_productive_hour: number | null;
  most_productive_day: string | null;
  hour_distribution: number[];
}

interface ProjectBreakdown {
  project_id: number;
  name: string;
  hours: number;
  billable_hours: number;
  entry_count: number;
  color: string;
}

interface HeatCell {
  date: string;
  hours: number;
  level: number;
}

interface ProductivityStats {
  ok: boolean;
  period: number;
  summary: {
    today_hours: number;
    week_hours: number;
    workday_today_hours: number;
    workday_week_hours: number;
    week_goal_hours: number;
    week_goal_percent: number;
    active_timer: unknown | null;
    billable_percent_week: number;
    top_project_week: { name: string; hours: number } | null;
  };
  daily_breakdown: DailyBreakdown[];
  daily_project_breakdown: DayProjectMap;
  streak: Streak;
  focus: FocusStats;
  projects: ProjectBreakdown[];
  heatmap: HeatCell[];
  insights: string[];
}

export default function Productivity() {
  const me = useMe();
  const workdayOn = me.modules.includes("workday");
  const query = useQuery({
    queryKey: ["dashboard", "productivity"],
    queryFn: () => api.get<ProductivityStats>("/api/v1/productivity/stats", { period: 30 }),
  });
  const data = query.data;
  const days = data?.daily_breakdown ?? [];
  const hasDaily = days.some((day) => day.hours > 0);
  const projectDays = data?.daily_project_breakdown;
  const hasProjectDays = Boolean(
    projectDays &&
      projectDays.dates.length > 0 &&
      projectDays.projects.length > 0 &&
      projectDays.projects.some((project) =>
        projectDays.dates.some((date) => (projectDays.hours_by_day_project[date]?.[String(project.id)] ?? 0) > 0),
      ),
  );
  const heatmap = data?.heatmap ?? [];
  return (
    <Stack gap="large">
      <PageHead
        title={t("My productivity")}
        sub={t("Your personal time tracking patterns, focus, and streaks.")}
        back={{ to: "/", label: t("Dashboard") }}
        actions={
          <Row>
            <HelpBox
              title={t("Analytics Help")}
              points={[
                t("Overview shows the patterns in your tracked time."),
                t("Trends show how your time changes over time."),
                t("Project analytics shows where your time goes."),
                t("Productivity shows your own numbers."),
              ]}
            />
            <Button onClick={() => void query.refetch()}>{t("Refresh")}</Button>
          </Row>
        }
      />
      <ErrorBox error={query.error} retry={() => void query.refetch()} />
      {query.isPending && <Loading />}
      {data && (
        <>
          <Grid min={14}>
            <StatTile
              label={t("Project hours today")}
              value={<Hours hours={data.summary.today_hours} />}
              hint={data.summary.active_timer ? <Badge tone="info">{t("Timer running")}</Badge> : undefined}
            />
            <div className="stack small">
              <StatTile
                label={t("This week")}
                value={<span><Hours hours={data.summary.week_hours} /> / <Hours hours={data.summary.week_goal_hours} /></span>}
                hint={t("{percent}% billable", { percent: data.summary.billable_percent_week })}
              />
              <Progress value={data.summary.week_goal_percent} label={t("This week")} tone="good" />
            </div>
            {workdayOn && (
              <StatTile
                label={t("Workday vs projects")}
                value={<Hours hours={data.summary.workday_today_hours} />}
                hint={<>{t("On projects today")}: <Hours hours={data.summary.today_hours} /> — {t("Shown separately — not summed")}</>}
              />
            )}
            <StatTile
              label={t("Streak")}
              value={<Num value={data.streak.current_streak} />}
              hint={t("Best: {days} days", { days: data.streak.longest_streak })}
            />
            <StatTile
              label={t("Avg session")}
              value={t("{minutes} min", { minutes: data.focus.avg_session_length_minutes })}
              hint={t("Most productive: {day}", { day: data.focus.most_productive_day ?? "—" })}
            />
          </Grid>

          <Card title={t("Daily hours")}>
            <Stack gap="small">
              <p className="muted">{t("Last 14 days, with daily goal reference")}</p>
              {hasDaily ? (
                <BarChart
                  label={t("Daily hours chart")}
                  categories={days.map((day) => shortDate(day.date))}
                  series={[
                    { name: t("Hours"), values: days.map((day) => day.hours) },
                    { name: t("Goal"), values: days.map((day) => day.goal_hours) },
                  ]}
                />
              ) : (
                <p className="muted">{t("No time tracked in the last 14 days.")}</p>
              )}
            </Stack>
          </Card>

          <Card title={t("Daily breakdown by project")}>
            <Stack gap="small">
              <p className="muted">{t("Last 14 days — where your time went each day")}</p>
              {hasProjectDays && projectDays ? (
                <BarChart
                  label={t("Daily project breakdown chart")}
                  categories={projectDays.dates.map((date) => shortDate(date))}
                  series={projectDays.projects.map((project) => ({
                    name: project.name,
                    values: projectDays.dates.map((date) => projectDays.hours_by_day_project[date]?.[String(project.id)] ?? 0),
                  }))}
                />
              ) : (
                <p className="muted">{t("No time tracked in the last 14 days.")}</p>
              )}
            </Stack>
          </Card>

          <Grid min={20}>
            <Card title={t("Project breakdown")}>
              <Stack gap="small">
                <p className="muted">{t("Top projects (last 30 days)")}</p>
                {data.projects.length === 0 ? (
                  <p className="muted">{t("No entries in the last 30 days")}</p>
                ) : (
                  <>
                    <PieChart
                      label={t("Project breakdown chart")}
                      categories={data.projects.map((project) => project.name)}
                      series={[{ name: t("Hours"), values: data.projects.map((project) => project.hours) }]}
                    />
                    <Stack gap="small">
                      {data.projects.map((project) => (
                        <Row key={project.project_id} between>
                          <span data-raw="">{project.name}</span>
                          <span><Hours hours={project.hours} /> · <Hours hours={project.billable_hours} /> {t("billable")}</span>
                        </Row>
                      ))}
                    </Stack>
                  </>
                )}
              </Stack>
            </Card>
            <Card title={t("Focus")}>
              <Stack gap="small">
                <p className="muted">{t("How and when you work best (last 30 days)")}</p>
                <Facts
                  items={[
                    [t("Most productive hour"), data.focus.most_productive_hour === null ? "—" : <span className="num" data-fmt="">{`${String(data.focus.most_productive_hour).padStart(2, "0")}:00`}</span>],
                    [t("Most productive day"), data.focus.most_productive_day ?? "—"],
                    [t("Longest session"), <Hours hours={data.focus.longest_session_hours} />],
                    [t("Entries per active day"), <Num value={data.focus.entries_per_day} decimals={2} />],
                    [t("Tracked days this month"), <><Num value={data.streak.tracked_days_this_month} /> / <Num value={data.streak.total_days_this_month} /></>],
                  ]}
                />
              </Stack>
            </Card>
          </Grid>

          <Card title={t("Activity heatmap")}>
            <Stack gap="small">
              <p className="muted">{t("Last 12 weeks of tracked time")}</p>
              {heatmap.length > 0 && (
                <HeatMap
                  label={t("Activity heatmap")}
                  categories={heatmap.map((cell) => shortDate(cell.date))}
                  series={[{ name: t("Hours"), values: heatmap.map((cell) => cell.hours) }]}
                />
              )}
            </Stack>
          </Card>

          <Card title={t("Insights")}>
            {data.insights.length === 0 ? (
              <p className="muted">{t("Start tracking time to unlock personal insights.")}</p>
            ) : (
              <ul>
                {data.insights.map((line, index) => (
                  <li key={index}><Data>{line}</Data></li>
                ))}
              </ul>
            )}
          </Card>
        </>
      )}
    </Stack>
  );
}
