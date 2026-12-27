// The main dashboard: the timer, alerts, and the widgets this person put on the dashboard.
import { useEffect, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  Badge,
  Button,
  Card,
  DateText,
  Dialog,
  ErrorBox,
  Form,
  Grid,
  LinkButton,
  Loading,
  Money,
  PageHead,
  Row,
  SortableList,
  Stack,
  t,
  useMe,
  useToast,
  useWidgets,
  type Values,
} from "../../kit";
import {
  clock,
  dashboardApi,
  prefToWidgetId,
  timerApi,
  useNow,
  useOverview,
  usePreferences,
  useTimerPage,
  widgetToPrefId,
  DEFAULT_WIDGET_ORDER,
  type TimerPage,
} from "./parts.tsx";

interface StartReply {
  timer?: { id?: number; task_id?: number | null };
  time_entry?: { id?: number };
}

function StartTimerDialog({
  open,
  onClose,
  page,
}: {
  open: boolean;
  onClose: () => void;
  page: TimerPage;
}) {
  const client = useQueryClient();
  const toast = useToast();
  const [projectId, setProjectId] = useState("");
  const tasks = useQuery({
    queryKey: ["dashboard", "tasks-for-project", projectId],
    queryFn: () => api.get<{ tasks: TimerPage["tasks"] }>(`/api/v1/timesheet/projects/${projectId}/tasks`),
    enabled: Boolean(projectId),
    retry: false,
  });
  const fields = [
    {
      name: "project_id",
      label: t("Project"),
      type: "choice" as const,
      options: [{ value: "", label: t("No project") }, ...page.projects.map((p) => ({ value: String(p.id), label: p.client_name ? `${p.name} (${p.client_name})` : p.name }))],
    },
    {
      name: "client_id",
      label: t("Client (no project)"),
      type: "choice" as const,
      options: [{ value: "", label: t("No client") }, ...page.clients.map((c) => ({ value: String(c.id), label: c.name }))],
      help: t("Choose a project, or a client for time without a project."),
    },
    {
      name: "task_id",
      label: t("Task"),
      type: "choice" as const,
      options: [{ value: "", label: t("No task") }, ...(tasks.data?.tasks ?? []).filter((task) => !task.closed).map((task) => ({ value: String(task.id), label: task.name }))],
    },
    { name: "notes", label: t("Notes"), type: "textarea" as const, maxLength: 5000 },
    { name: "tags", label: t("Tags"), type: "tags" as const, suggestions: page.tags },
    { name: "start_time", label: t("Start time"), type: "text" as const, help: t("Like 2026-03-04T09:30 in your time zone. Leave empty to start now."), placeholder: "2026-03-04T09:30" },
  ];
  const submit = async (values: Values) => {
    const tags = Array.isArray(values.tags) ? (values.tags as string[]) : [];
    const reply = await api.post<StartReply>(`${timerApi}/start`, {
      project_id: values.project_id ? Number(values.project_id) : null,
      client_id: values.client_id ? Number(values.client_id) : null,
      task_id: values.task_id ? Number(values.task_id) : null,
      notes: values.notes ? String(values.notes) : null,
      start_time_override: values.start_time ? String(values.start_time) : null,
    });
    const entryId = reply.timer?.id ?? reply.time_entry?.id;
    if (tags.length && entryId) {
      await api.put(`/api/v1/time-entries/${entryId}`, { tags: tags.join(", ") });
    }
    await Promise.all([
      client.invalidateQueries({ queryKey: ["dashboard", "timer-page"] }),
      client.invalidateQueries({ queryKey: ["dashboard", "overview"] }),
    ]);
    toast(t("Timer started successfully"));
    onClose();
  };
  return (
    <Dialog open={open} title={t("Start Timer")} onClose={onClose} wide>
      <Form
        fields={fields}
        values={{ project_id: "", client_id: "", task_id: "", notes: "", tags: [], start_time: "" }}
        submitLabel={t("Start Timer")}
        cancelLabel={t("Cancel")}
        onCancel={onClose}
        onChange={(next) => {
          const nextProject = String(next.project_id ?? "");
          if (nextProject !== projectId) setProjectId(nextProject);
        }}
        onSubmit={submit}
      />
    </Dialog>
  );
}

function TimerHero() {
  const client = useQueryClient();
  const toast = useToast();
  const page = useTimerPage();
  const overview = useOverview();
  const [dialogOpen, setDialogOpen] = useState(false);
  const status = page.data?.status;
  const timer = status?.active ? status.timer ?? null : null;
  const paused = Boolean(timer?.paused);
  const now = useNow(Boolean(timer) && !paused);
  const elapsed = timer
    ? (timer.current_duration ?? 0) + (paused ? 0 : Math.max(0, Math.floor((now - (page.dataUpdatedAt || now)) / 1000)))
    : 0;

  const act = async (path: string, body?: unknown, message?: string) => {
    try {
      await api.post(path, body);
      await Promise.all([
        client.invalidateQueries({ queryKey: ["dashboard", "timer-page"] }),
        client.invalidateQueries({ queryKey: ["dashboard", "overview"] }),
        client.invalidateQueries({ queryKey: ["timer-status"] }),
      ]);
      if (message) toast(message);
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };

  const repeatLast = async () => {
    const context = overview.data?.last_timer_context;
    if (!context) return;
    try {
      const reply = await api.post<StartReply>(`${timerApi}/start`, {
        project_id: context.project_id,
        client_id: context.project_id ? null : context.client_id,
        task_id: context.task_id,
        notes: context.notes || null,
      });
      const entryId = reply.timer?.id ?? reply.time_entry?.id;
      if (context.tags && entryId) {
        await api.put(`/api/v1/time-entries/${entryId}`, { tags: context.tags });
      }
      await Promise.all([
        client.invalidateQueries({ queryKey: ["dashboard", "timer-page"] }),
        client.invalidateQueries({ queryKey: ["dashboard", "overview"] }),
      ]);
      toast(t("Timer started successfully"));
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };

  const latest = overview.data?.recent_entries?.[0];

  return (
    <Card title={t("Timer")}>
      <Stack gap="small">
        <ErrorBox error={page.error} retry={() => void page.refetch()} />
        {page.isPending && <Loading />}
        {status && (
          <>
            {timer ? (
              <>
                <Row between>
                  <Row>
                    {paused ? <Badge tone="warn">{t("Paused")}</Badge> : <Badge tone="info">{t("Running")}</Badge>}
                    <strong data-raw="">{timer.project_name || timer.client_name || t("No project")}</strong>
                    {timer.task_name && <span className="muted"><span data-raw="">{timer.task_name}</span></span>}
                  </Row>
                  <span className="num" data-fmt="">{clock(elapsed)}</span>
                </Row>
                <p className="muted">
                  {t("Started at")} <DateText value={timer.start_time} />
                </p>
                {!paused && (
                  <Row>
                    <span className="muted">{t("Adjust time")}:</span>
                    <Button small onClick={() => void act(`${timerApi}/adjust`, { delta_minutes: -15 })} aria-label={t("Subtract 15 min")}>−15</Button>
                    <Button small onClick={() => void act(`${timerApi}/adjust`, { delta_minutes: -5 })} aria-label={t("Subtract 5 min")}>−5</Button>
                    <Button small onClick={() => void act(`${timerApi}/adjust`, { delta_minutes: 5 })} aria-label={t("Add 5 min")}>+5</Button>
                    <Button small onClick={() => void act(`${timerApi}/adjust`, { delta_minutes: 15 })} aria-label={t("Add 15 min")}>+15</Button>
                  </Row>
                )}
                <Row>
                  {paused ? (
                    <Button variant="primary" onClick={() => void act(`${timerApi}/resume`, undefined, t("Timer resumed"))}>{t("Resume")}</Button>
                  ) : (
                    <Button onClick={() => void act(`${timerApi}/pause`, undefined, t("Timer paused"))}>{t("Pause")}</Button>
                  )}
                  <Button variant="danger" onClick={() => void act(`${timerApi}/stop`, undefined, t("Timer stopped"))}>{t("Stop & save")}</Button>
                </Row>
              </>
            ) : (
              <>
                <p className="muted">{t("No active timer.")}</p>
                <Row>
                  <Button variant="primary" onClick={() => setDialogOpen(true)}>{t("Start Timer")}</Button>
                  {overview.data?.last_timer_context && (
                    <Button onClick={() => void repeatLast()}>{t("Repeat last")}</Button>
                  )}
                </Row>
                {latest ? (
                  <p className="muted">
                    {t("Or resume a recent session below.")}{" "}
                    <Button small onClick={() => void act(`${timerApi}/resume/${latest.id}`, undefined, t("Timer resumed"))}>
                      {latest.project_name
                        ? t("Resume last session ({name})", { name: latest.project_name })
                        : latest.client_name
                          ? t("Resume last session ({name})", { name: latest.client_name })
                          : t("Resume last session")}
                    </Button>
                  </p>
                ) : (
                  <p className="muted">{t("Click \"Start Timer\" above to begin tracking your time.")}</p>
                )}
              </>
            )}
          </>
        )}
      </Stack>
      {page.data && <StartTimerDialog open={dialogOpen} onClose={() => setDialogOpen(false)} page={page.data} />}
    </Card>
  );
}

function CustomizeDialog({
  open,
  onClose,
  widgets,
  prefs,
}: {
  open: boolean;
  onClose: () => void;
  widgets: ReturnType<typeof useWidgets>;
  prefs: { widget_order: string[]; widget_ids: string[] } | undefined;
}) {
  const client = useQueryClient();
  const toast = useToast();
  const labels = new Map(widgets.map((w) => [widgetToPrefId(w.id), t(w.label)]));
  const available = widgets.map((w) => widgetToPrefId(w.id));
  const isDefault = prefs ? JSON.stringify(prefs.widget_ids) === JSON.stringify(DEFAULT_WIDGET_ORDER) : true;
  const initial = (() => {
    const fromPrefs = (prefs?.widget_order ?? []).map(prefToWidgetId).filter((id) => widgets.some((w) => w.id === id)).map(widgetToPrefId);
    const unique = [...new Set(fromPrefs)];
    if (!isDefault) return unique;
    for (const id of available) if (!unique.includes(id)) unique.push(id);
    return unique;
  })();
  const [visible, setVisible] = useState<string[]>(initial);
  const [error, setError] = useState("");
  const [askingReset, setAskingReset] = useState(false);
  const hidden = available.filter((id) => !visible.includes(id));
  const labelOf = (id: string) => labels.get(id) ?? t(id);
  const save = async () => {
    if (!visible.length) {
      setError(t("Select at least one widget."));
      return;
    }
    try {
      await api.post(`${dashboardApi}/preferences`, { widget_ids: visible, widget_order: visible });
      await client.invalidateQueries({ queryKey: ["dashboard", "preferences"] });
      toast(t("Dashboard layout saved"));
      onClose();
    } catch (e) {
      setError((e as Error).message);
    }
  };
  const reset = async () => {
    try {
      await api.post(`${dashboardApi}/preferences`, { reset: true });
      await client.invalidateQueries({ queryKey: ["dashboard", "preferences"] });
      toast(t("Dashboard layout reset"));
      setAskingReset(false);
      onClose();
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };
  return (
    <Dialog
      open={open}
      title={t("Customize layout")}
      onClose={onClose}
      wide
      actions={
        <>
          <Button onClick={() => setAskingReset(true)}>{t("Reset")}</Button>
          <Button onClick={onClose}>{t("Cancel")}</Button>
          <Button variant="primary" onClick={() => void save()}>{t("Save")}</Button>
        </>
      }
    >
      <Stack gap="small">
        {error && <p className="error-text">{error}</p>}
        <p className="muted">{t("Drag a widget, or use its arrow keys, to change the order.")}</p>
        <SortableList<{ id: string }>
          items={visible.map((id) => ({ id }))}
          id={(item) => item.id}
          name={(item) => labelOf(item.id)}
          label={t("Widgets on the dashboard")}
          onReorder={(ids) => setVisible(ids)}
          render={(item) => (
            <Row between>
              <span>{labelOf(item.id)}</span>
              <Button small onClick={() => setVisible((old) => old.filter((id) => id !== item.id))}>{t("Remove")}</Button>
            </Row>
          )}
        />
        <h3>{t("Add a widget back to the dashboard")}</h3>
        {hidden.length === 0 ? (
          <p className="muted">{t("All widgets are on the dashboard.")}</p>
        ) : (
          <Row>
            {hidden.map((id) => (
              <Button key={id} small onClick={() => setVisible((old) => [...old, id])}>{t("Add {name}", { name: labelOf(id) })}</Button>
            ))}
          </Row>
        )}
      </Stack>
      <Dialog
        open={askingReset}
        title={t("Reset dashboard layout to defaults?")}
        onClose={() => setAskingReset(false)}
        actions={
          <>
            <Button onClick={() => setAskingReset(false)}>{t("Cancel")}</Button>
            <Button variant="danger" onClick={() => void reset()}>{t("Reset")}</Button>
          </>
        }
      >
        <p>{t("The dashboard shows every widget in the default order again.")}</p>
      </Dialog>
    </Dialog>
  );
}


const TOUR_KEY = "twb.onboarding.completed";

const TOUR_STEPS = 3;

function tourText(step: number): { title: string; text: string } {
  if (step === 0) {
    return {
      title: t("1. Create a client"),
      text: t("Start with a client so projects and invoices have somewhere to bill. Open Clients and add your first one."),
    };
  }
  if (step === 1) {
    return {
      title: t("2. Create a project"),
      text: t("Projects hold the work you track. Open Projects, create one, and link it to your client."),
    };
  }
  return {
    title: t("3. Start the timer"),
    text: t("Use the timer above or in the top bar. Live timers run on the server even if you close the browser."),
  };
}

function ProductTour({ open, onClose }: { open: boolean; onClose: (completed: boolean) => void }) {
  const [step, setStep] = useState(0);
  const content = tourText(step);
  const last = step === TOUR_STEPS - 1;
  return (
    <Dialog
      open={open}
      title={content.title}
      onClose={() => onClose(false)}
      actions={
        <>
          <Button onClick={() => onClose(true)}>{t("Skip")}</Button>
          <Button disabled={step === 0} onClick={() => setStep((old) => Math.max(0, old - 1))}>{t("Previous")}</Button>
          {last ? (
            <Button variant="primary" onClick={() => onClose(true)}>{t("Complete")}</Button>
          ) : (
            <Button variant="primary" onClick={() => setStep((old) => Math.min(TOUR_STEPS - 1, old + 1))}>{t("Next")}</Button>
          )}
        </>
      }
    >
      <Stack gap="small">
        <p>{content.text}</p>
        <p className="muted">{t("Step {step} of {total}", { step: step + 1, total: TOUR_STEPS })}</p>
      </Stack>
    </Dialog>
  );
}

export default function Dashboard() {
  const me = useMe();
  const prefs = usePreferences();
  const overview = useOverview();
  const widgets = useWidgets("dashboard");
  const [customize, setCustomize] = useState(false);
  const [tourOpen, setTourOpen] = useState(false);
  useEffect(() => {
    let done = false;
    try {
      done = localStorage.getItem(TOUR_KEY) === "true";
    } catch {
      done = true;
    }
    if (done) return;
    const timer = window.setTimeout(() => setTourOpen(true), 1200);
    return () => window.clearTimeout(timer);
  }, []);
  const finishTour = (completed: boolean) => {
    if (completed) {
      try {
        localStorage.setItem(TOUR_KEY, "true");
      } catch {
        // No storage: the tour asks again on the next visit.
      }
    }
    setTourOpen(false);
  };
  const workdayOn = me.modules.includes("workday");
  const violations = useQuery({
    queryKey: ["dashboard", "violations"],
    queryFn: () => api.get<{ items: unknown[]; total: number }>("/api/v1/workday/violations"),
    enabled: workdayOn,
    retry: false,
  });
  const ordered = (() => {
    const wanted = (prefs.data?.widget_order ?? []).map(prefToWidgetId);
    const isDefault = prefs.data ? JSON.stringify(prefs.data.widget_ids) === JSON.stringify(DEFAULT_WIDGET_ORDER) : true;
    const list: typeof widgets = [];
    for (const id of wanted) {
      const found = widgets.find((w) => w.id === id);
      if (found && !list.some((w) => w.id === found.id)) list.push(found);
    }
    if (isDefault) {
      for (const widget of widgets) if (!list.some((w) => w.id === widget.id)) list.push(widget);
    }
    return list;
  })();
  const overdue = overview.data?.overdue_invoices;
  return (
    <Stack gap="large">
      <PageHead
        title={t("Dashboard")}
        sub={t("Here's a quick overview of your work.")}
        actions={
          <>
            <Button onClick={() => setTourOpen(true)}>{t("Restart Product Tour")}</Button>
            <Button onClick={() => setCustomize(true)}>{t("Customize layout")}</Button>
          </>
        }
      />
      <ErrorBox error={overview.error} retry={() => void overview.refetch()} />
      {violations.data && violations.data.items.length > 0 && (
        <Card title={t("Working time limit exceeded")}>
          <Stack gap="small">
            <p>{t("Please submit a justification for the time you worked beyond the allowed limit.")}</p>
            <div><LinkButton to="/workday/violations" variant="primary">{t("Review and justify")}</LinkButton></div>
          </Stack>
        </Card>
      )}
      {overdue && (
        <Card title={t("Overdue invoices")}>
          <Stack gap="small">
            <p>
              {t("{count} invoice(s) overdue", { count: overdue.count })} —{" "}
              <Money value={overdue.total_outstanding} /> {t("outstanding")}
            </p>
            <div><LinkButton to={overdue.url} variant="primary">{t("Review invoices")}</LinkButton></div>
          </Stack>
        </Card>
      )}
      <TimerHero />
      {prefs.isPending ? <Loading /> : <Grid min={22}>{ordered.map((w) => <w.component key={w.id} />)}</Grid>}
      {customize && prefs.data && <CustomizeDialog open={customize} onClose={() => setCustomize(false)} widgets={widgets} prefs={prefs.data} />}
      {customize && !prefs.data && prefs.isPending && <Loading />}
      <ProductTour open={tourOpen} onClose={finishTour} />
    </Stack>
  );
}
