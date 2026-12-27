// The dashboard widgets of this area: today's progress, quick start, recent entries, insights,
// log time, tasks due today, upcoming deadlines, time by project and top projects.
import { useState, type CSSProperties } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "react-router";
import {
  api,
  Badge,
  BarChart,
  Button,
  Card,
  ConfirmDelete,
  DateText,
  ErrorBox,
  Form,
  Hours,
  LinkButton,
  Loading,
  Money,
  Num,
  Progress,
  Row,
  Stack,
  StatTile,
  parseHours,
  t,
  useMe,
  useToast,
  type Values,
} from "../../kit";
import {
  daysUntil,
  dueLabel,
  timerApi,
  todayString,
  useOverview,
  useTimerPage,
  useValueDashboard,
  shortDate,
  type GamificationMe,
  type WeekComparison,
} from "./parts.tsx";

export function TodayProgressWidget() {
  const overview = useOverview();
  const timer = useTimerPage();
  const stats = overview.data?.stats;
  const target = overview.data?.standard_hours_per_day ?? 0;
  const todaySeconds = (stats?.today_hours ?? 0) * 3600;
  const pct = target > 0 ? Math.min(100, (todaySeconds / (target * 3600)) * 100) : 0;
  const running = Boolean(timer.data?.status.active);
  return (
    <Card
      title={t("Today's progress")}
      actions={running ? <Badge tone="info">{t("Timer running")}</Badge> : undefined}
    >
      <Stack gap="small">
        <ErrorBox error={overview.error} retry={() => void overview.refetch()} />
        {overview.isPending && <Loading />}
        {overview.data && (
          <>
            <p className="muted">{t("Track toward your daily target")}</p>
            <Row between>
              <span><Hours seconds={todaySeconds} /> / <Hours seconds={target * 3600} /></span>
              <strong data-fmt="">{Math.round(pct)}%</strong>
            </Row>
            <Progress value={pct} label={t("Today's progress")} tone={pct >= 100 ? "good" : "info"} />
            <p className="muted">
              {t("This week:")} <Hours hours={overview.data.week_utilization.billable_hours} /> {t("billable")} /{" "}
              <Hours hours={overview.data.week_utilization.total_hours} />
            </p>
          </>
        )}
      </Stack>
    </Card>
  );
}

export function QuickStartWidget() {
  const client = useQueryClient();
  const toast = useToast();
  const overview = useOverview();
  const combos = overview.data?.recent_combos ?? [];
  const start = async (projectId: number, taskId: number | null) => {
    try {
      await api.post(`${timerApi}/start`, { project_id: projectId, task_id: taskId });
      await Promise.all([
        client.invalidateQueries({ queryKey: ["dashboard", "timer-page"] }),
        client.invalidateQueries({ queryKey: ["dashboard", "overview"] }),
      ]);
      toast(t("Timer started successfully"));
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };
  return (
    <Card title={t("Quick start")}>
      <Stack gap="small">
        <p className="muted">{t("Start the timer for a recent project")}</p>
        {combos.length === 0 && <p className="muted">{t("Start a timer on a project and it appears here.")}</p>}
        {combos.map((combo) => (
          <Button key={`${combo.project_id}-${combo.task_id ?? 0}`} onClick={() => void start(combo.project_id, combo.task_id)}>
            <span data-raw="">{combo.project_name ?? t("No project")}</span>
            {combo.task_name ? <span className="muted"> · <span data-raw="">{combo.task_name}</span></span> : null}
          </Button>
        ))}
      </Stack>
    </Card>
  );
}

export function RecentEntriesWidget() {
  const client = useQueryClient();
  const toast = useToast();
  const me = useMe();
  const overview = useOverview();
  const [deleting, setDeleting] = useState<number | null>(null);
  const entries = overview.data?.recent_entries ?? [];
  const refresh = () =>
    Promise.all([
      client.invalidateQueries({ queryKey: ["dashboard", "overview"] }),
      client.invalidateQueries({ queryKey: ["time-entries"] }),
    ]);
  const resume = async (id: number) => {
    try {
      await api.post(`${timerApi}/resume/${id}`);
      await refresh();
      toast(t("Timer resumed"));
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };
  const remove = async (id: number) => {
    await api.del(`/api/v1/time-entries/${id}`);
    await refresh();
    toast(t("Time entry deleted"));
  };
  return (
    <Card title={t("Recent Entries")} actions={<LinkButton to="/time-entries" small>{t("View all")}</LinkButton>}>
      <Stack gap="small">
        <ErrorBox error={overview.error} retry={() => void overview.refetch()} />
        {overview.isPending && <Loading />}
        {overview.data && entries.length === 0 && <p className="muted">{t("No entries in the last 7 days.")}</p>}
        {entries.map((entry) => {
          const notes = entry.notes ? entry.notes.split("\n")[0] : "";
          return (
            <div key={entry.id} className="stack small">
              <Row between>
                <strong>
                  {entry.project_id && entry.project_name ? (
                    <Link to={`/projects/${entry.project_id}`} data-raw="">{entry.project_name}</Link>
                  ) : entry.client_name ? (
                    <span data-raw="">{entry.client_name}</span>
                  ) : (
                    <span className="muted">{t("N/A")}</span>
                  )}
                </strong>
                <span className="num" data-fmt=""><Hours seconds={entry.duration_seconds} /></span>
              </Row>
              {(entry.task_name || notes) && (
                <p className="muted">
                  {entry.task_name && <span data-raw="">{entry.task_name}</span>}
                  {entry.task_name && notes ? " · " : ""}
                  {notes && <span data-raw="">{notes.length > 80 ? `${notes.slice(0, 80)}…` : notes}</span>}
                </p>
              )}
              <p className="muted"><DateText value={entry.start_time} /></p>
              <Row>
                <Button small onClick={() => void resume(entry.id)}>{t("Resume")}</Button>
                <LinkButton to={`/time-entries/${entry.id}/edit`} small>{t("Edit entry")}</LinkButton>
                {(me.user.is_admin || entry.user_id === me.user.id) && (
                  <Button small variant="danger" onClick={() => setDeleting(entry.id)}>{t("Delete entry")}</Button>
                )}
              </Row>
            </div>
          );
        })}
      </Stack>
      <ConfirmDelete
        open={deleting !== null}
        title={t("Delete Time Entry")}
        lost={t("This time entry and its hours will be lost. This action cannot be undone.")}
        onClose={() => setDeleting(null)}
        onDelete={() => (deleting !== null ? remove(deleting) : undefined)}
      />
    </Card>
  );
}

export function InsightsWidget() {
  const me = useMe();
  const overview = useOverview();
  const value = useValueDashboard();
  const comparison = useQuery({
    queryKey: ["dashboard", "week-comparison"],
    queryFn: () => api.get<WeekComparison>("/api/v1/reports/week-comparison"),
  });
  const gamificationOn = me.modules.includes("gamification");
  const badges = useQuery({
    queryKey: ["dashboard", "gamification-me"],
    queryFn: () => api.get<GamificationMe>("/api/v1/gamification/me"),
    enabled: gamificationOn,
    retry: false,
  });
  const data = overview.data;
  const vd = value.data;
  const cmp = comparison.data;
  return (
    <Card title={t("Insights")}>
      <Stack gap="large">
        <ErrorBox error={overview.error} retry={() => void overview.refetch()} />
        {overview.isPending && <Loading />}
        {data && (
          <Stack gap="small">
            <p className="muted">{t("Week/month stats, focus, badges, and trends")}</p>
            <div className="grid" style={{ "--min": "13rem" } as CSSProperties}>
              <StatTile
                label={t("Project hours this week")}
                value={<Hours hours={data.stats.week_hours} />}
                hint={data.stats.week_overtime_hours > 0 ? t("+ {hours} h overtime", { hours: data.stats.week_overtime_hours }) : undefined}
              />
              <StatTile
                label={t("Month's Hours")}
                value={<Hours hours={data.stats.month_hours} />}
                hint={<>{t("Overtime (YTD)")}: <Hours hours={data.stats.overtime_ytd_hours} /></>}
              />
              <StatTile
                label={t("Utilization this month")}
                value={<span data-fmt="">{data.month_utilization.rate}%</span>}
                hint={<><Hours hours={data.month_utilization.billable_hours} /> {t("billable")} / <Hours hours={data.month_utilization.total_hours} /></>}
              />
              <StatTile
                label={t("Focus today")}
                value={<Num value={data.focus_today.cycles} />}
                hint={t("{minutes} min · {sessions} sessions", { minutes: data.focus_today.minutes, sessions: data.focus_today.sessions })}
              />
            </div>
            <Row>
              <LinkButton to="/focus" small>{t("Start Focus session")}</LinkButton>
              <LinkButton to="/timer" small>{t("Open timer")}</LinkButton>
              <LinkButton to="/reports/summary" small>{t("Open report")}</LinkButton>
            </Row>
            {badges.data && (
              <p className="muted">
                {t("Badges")}: <Num value={badges.data.points} /> {t("pts")} ·{" "}
                {t("{count} earned", { count: badges.data.badges.length })}{" "}
                <LinkButton to="/leaderboard" small>{t("Leaderboard")}</LinkButton>
              </p>
            )}
          </Stack>
        )}
        <Stack gap="small">
          <h3>{t("Value insights")}</h3>
          <p className="muted">{t("Your tracked time at a glance")}</p>
          <ErrorBox error={value.error} retry={() => void value.refetch()} />
          {value.isPending && <Loading />}
          {vd && vd.entries_count === 0 && <p className="muted">{t("Start tracking to see your productivity insights here.")}</p>}
          {vd && vd.entries_count > 0 && (
            <>
              <div className="grid" style={{ "--min": "10rem" } as CSSProperties}>
                <StatTile label={t("Total hours tracked")} value={<Hours hours={vd.total_hours} />} />
                <StatTile label={t("Time entries")} value={<Num value={vd.entries_count} />} />
                <StatTile label={t("Active days")} value={<Num value={vd.active_days} />} />
                <StatTile label={t("Avg session length")} value={<Hours hours={vd.avg_session_length} />} />
              </div>
              <BarChart
                label={t("Hours per day last seven days")}
                categories={vd.last_7_days.map((day) => shortDate(day.date))}
                series={[{ name: t("Hours"), values: vd.last_7_days.map((day) => day.hours) }]}
              />
              <p className="muted">
                {t("Most productive day")}: {vd.most_productive_day ? <DataText value={vd.most_productive_day} /> : "—"}
              </p>
              {vd.estimated_value_tracked !== null && (
                <p>
                  {t("Estimated value tracked")} ({vd.estimated_value_currency}):{" "}
                  <Money value={vd.estimated_value_tracked} currency={vd.estimated_value_currency} />
                </p>
              )}
            </>
          )}
        </Stack>
        {cmp && (
          <Stack gap="small">
            <h3>{t("This week vs last week")}</h3>
            <p className="muted">{t("Hours per day (Mon–today vs same days last week)")}</p>
            <Row between>
              <span>{t("This week")}: <Hours hours={cmp.current_week.total_hours} /></span>
              <span className="muted">{t("Last week")}: <Hours hours={cmp.last_week.total_hours} /></span>
            </Row>
            <BarChart
              label={t("This week and last week hours by day")}
              categories={cmp.current_week.by_day.map((day) => shortDate(day.day))}
              series={[
                { name: t("This week"), values: cmp.current_week.by_day.map((day) => day.hours) },
                { name: t("Last week"), values: cmp.last_week.by_day.map((day) => day.hours) },
              ]}
            />
          </Stack>
        )}
      </Stack>
    </Card>
  );
}

function DataText({ value }: { value: string }) {
  return <span data-raw="">{value}</span>;
}

export function QuickLogWidget() {
  const client = useQueryClient();
  const toast = useToast();
  const page = useTimerPage();
  const [open, setOpen] = useState(false);
  const [projectId, setProjectId] = useState("");
  const tasks = useQuery({
    queryKey: ["dashboard", "tasks-for-project", projectId],
    queryFn: () => api.get<{ tasks: { id: number; name: string; closed: boolean }[] }>(`/api/v1/timesheet/projects/${projectId}/tasks`),
    enabled: Boolean(projectId),
    retry: false,
  });
  const projects = page.data?.projects ?? [];
  const fields = [
    { name: "duration", label: t("Duration"), type: "text" as const, required: true, placeholder: t("e.g. 2h 30m or 2.5"), help: t("Hours and minutes, or decimal hours") },
    { name: "date", label: t("Date"), type: "date" as const, required: true },
    {
      name: "project_id",
      label: t("Project"),
      type: "choice" as const,
      required: true,
      options: projects.map((p) => ({ value: String(p.id), label: p.client_name ? `${p.name} (${p.client_name})` : p.name })),
    },
    {
      name: "task_id",
      label: t("Task (optional)"),
      type: "choice" as const,
      options: [{ value: "", label: t("No task") }, ...(tasks.data?.tasks ?? []).filter((task) => !task.closed).map((task) => ({ value: String(task.id), label: task.name }))],
    },
    { name: "notes", label: t("Notes (optional)"), type: "textarea" as const, maxLength: 5000 },
  ];
  const submit = async (values: Values) => {
    const seconds = parseHours(String(values.duration ?? ""));
    if (seconds === null || seconds <= 0) throw new Error(t("Please enter hours as 1:30 or 1.5."));
    await api.post("/api/v1/time-entries", {
      date: String(values.date),
      duration_seconds: seconds,
      project_id: Number(values.project_id),
      task_id: values.task_id ? Number(values.task_id) : null,
      notes: values.notes ? String(values.notes) : null,
      source: "manual",
    });
    await Promise.all([
      client.invalidateQueries({ queryKey: ["dashboard", "overview"] }),
      client.invalidateQueries({ queryKey: ["time-entries"] }),
    ]);
    toast(t("Time entry created successfully"));
    setOpen(false);
  };
  return (
    <Card title={t("Log Time")}>
      <Stack gap="small">
        <p className="muted">{t("Record past hours without starting a timer")}</p>
        {!open && (
          <div>
            <Button variant="primary" onClick={() => setOpen(true)}>{t("Log Time")}</Button>
          </div>
        )}
        {open && (
          <Form
            fields={fields}
            values={{ duration: "", date: todayString(), project_id: projects[0] ? String(projects[0].id) : "", task_id: "", notes: "" }}
            submitLabel={t("Log Time")}
            cancelLabel={t("Cancel")}
            onCancel={() => setOpen(false)}
            onChange={(next) => setProjectId(String(next.project_id ?? ""))}
            onSubmit={submit}
          />
        )}
      </Stack>
    </Card>
  );
}

export function TasksDueWidget() {
  const client = useQueryClient();
  const toast = useToast();
  const overview = useOverview();
  const tasks = overview.data?.tasks_due_today ?? [];
  const complete = async (id: number) => {
    try {
      await api.post(`/api/v1/tasks/${id}/status`, { status: "done" });
      await client.invalidateQueries({ queryKey: ["dashboard", "overview"] });
      toast(t("Task marked complete"));
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };
  return (
    <Card title={t("Tasks Due Today")} actions={<LinkButton to="/tasks" small>{t("View all")}</LinkButton>}>
      <Stack gap="small">
        <ErrorBox error={overview.error} retry={() => void overview.refetch()} />
        {overview.isPending && <Loading />}
        {overview.data && tasks.length === 0 && <p className="muted">{t("No tasks due today.")}</p>}
        {tasks.map((task) => (
          <Row key={task.id} between>
            <Row>
              <input
                type="checkbox"
                aria-label={t("Mark complete: {name}", { name: task.name })}
                onChange={() => void complete(task.id)}
              />
              <div>
                <Link to={`/tasks/${task.id}`} data-raw="">{task.name}</Link>
                <div className="muted">
                  {task.project_name && <span data-raw="">{task.project_name}</span>}{" "}
                  {task.is_overdue && <Badge tone="bad">{t("Overdue")}</Badge>}{" "}
                  <DateText value={task.due_date} />
                </div>
              </div>
            </Row>
          </Row>
        ))}
      </Stack>
    </Card>
  );
}

export function UpcomingDeadlinesWidget() {
  const overview = useOverview();
  const today = todayString();
  const items = overview.data?.upcoming_deadlines ?? [];
  return (
    <Card title={t("Upcoming deadlines")} actions={<span className="muted">{t("Next 7 days")}</span>}>
      <Stack gap="small">
        <ErrorBox error={overview.error} retry={() => void overview.refetch()} />
        {overview.isPending && <Loading />}
        {overview.data && items.length === 0 && <p className="muted">{t("No deadlines in the next 7 days.")}</p>}
        {items.map((item, index) => {
          const days = daysUntil(item.due_date, today);
          const tone = days <= 1 ? "bad" : days <= 2 ? "warn" : "good";
          const to = item.kind === "milestone" && item.project_id ? `/projects/${item.project_id}/milestones` : item.task_id ? `/tasks/${item.task_id}` : "/tasks";
          return (
            <Row key={`${item.kind}-${index}`} between>
              <div>
                <Link to={to} data-raw="">{item.name}</Link>
                <div className="muted">
                  {item.project_name && <span data-raw="">{item.project_name}</span>}{" "}
                  {item.kind === "milestone" ? t("Milestone") : t("Task")} · <DateText value={item.due_date} />
                </div>
              </div>
              <Badge tone={tone}>{dueLabel(days)}</Badge>
            </Row>
          );
        })}
      </Stack>
    </Card>
  );
}

export function TimeByProjectWidget() {
  const overview = useOverview();
  const chart = overview.data?.time_by_project;
  return (
    <Card title={t("Time by project (last 7 days)")} actions={<LinkButton to="/reports/summary" small>{t("View report")}</LinkButton>}>
      <Stack gap="small">
        <ErrorBox error={overview.error} retry={() => void overview.refetch()} />
        {overview.isPending && <Loading />}
        {chart && chart.series.length === 0 && (
          <>
            <p className="muted">{t("No time logged in the last 7 days.")}</p>
            <p className="muted">{t("Start tracking to see distribution here.")}</p>
          </>
        )}
        {chart && chart.series.length > 0 && (
          <BarChart
            label={t("Time distribution by project for the last 7 days")}
            categories={chart.chart_labels}
            series={[{ name: t("Hours"), values: chart.chart_hours }]}
          />
        )}
      </Stack>
    </Card>
  );
}

export function TopProjectsWidget() {
  const overview = useOverview();
  const projects = overview.data?.top_projects ?? [];
  const max = projects[0]?.hours ?? 1;
  return (
    <Card title={t("Top Projects (30 days)")}>
      <Stack gap="small">
        <ErrorBox error={overview.error} retry={() => void overview.refetch()} />
        {overview.isPending && <Loading />}
        {overview.data && projects.length === 0 && (
          <>
            <p className="muted">{t("No activity in the last 30 days.")}</p>
            <p className="muted">{t("Start tracking time on projects to see them here.")}</p>
          </>
        )}
        {projects.map((project, index) => (
          <div key={project.project_id} className="stack small">
            <Row between>
              <Row>
                <Badge>{index + 1}</Badge>
                <Link to={`/projects/${project.project_id}`} data-raw="">{project.project_name}</Link>
              </Row>
              <Hours hours={project.hours} />
            </Row>
            <Progress value={max > 0 ? (project.hours / max) * 100 : 0} label={t("Hours")} />
            <p className="muted">{t("Billable")}: <Hours hours={project.billable_hours} /></p>
          </div>
        ))}
      </Stack>
    </Card>
  );
}
