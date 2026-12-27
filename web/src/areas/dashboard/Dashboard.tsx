// The main dashboard: the timer, alerts, and the widgets this person put on the dashboard.
import { useEffect, useRef, useState } from "react";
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
  HelpBox,
  LinkButton,
  Loading,
  Money,
  PageHead,
  Row,
  Stack,
  t,
  TOUR_KEY,
  useMe,
  useToast,
  useWidgets,
  type Values,
} from "../../kit";
import { GridBoard, type GridCell } from "./GridBoard.tsx";
import {
  clock,
  dashboardApi,
  layoutCells,
  newCellFor,
  sizeOf,
  timerApi,
  useNow,
  useOverview,
  usePreferences,
  useTimerPage,
  widgetToPrefId,
  type TimerPage,
} from "./parts.tsx";
import type { PreferencesReply } from "./types/index.ts";

interface StartReply {
  timer?: { id?: number; task_id?: number | null };
  time_entry?: { id?: number };
}

interface Suggestion {
  project_id: number | null;
  project_name: string | null;
  task_id: number | null;
  task_name: string | null;
  notes: string;
  tags: string;
  billable: boolean;
  confidence: string;
  source: string;
}

/** The AI suggestion chips of the old dashboard: shown only when there is a suggestion. */
function Suggestions({ onPick }: { onPick?: (suggestion: Suggestion) => void }) {
  const [items, setItems] = useState<Suggestion[] | null>(null);
  const [busy, setBusy] = useState(false);
  const load = async (rich: boolean) => {
    setBusy(true);
    try {
      const reply = await api.get<{ ok: boolean; suggestions: Suggestion[] }>("/api/ai/suggest", rich ? { rich: true } : undefined);
      setItems(Array.isArray(reply.suggestions) ? reply.suggestions : []);
    } catch {
      setItems([]);
    } finally {
      setBusy(false);
    }
  };
  useEffect(() => {
    void load(false);
  }, []);
  if (!items || items.length === 0) return null;
  return (
    <div className="suggestions" aria-live="polite">
      <Row between>
        <span className="suggest-title">✦ {t("Suggested for you")}</span>
        <Button small onClick={() => void load(true)} disabled={busy} aria-label={t("Refresh suggestions")}>
          {t("Refresh")}
        </Button>
      </Row>
      <Row>
        {items.map((suggestion, index) => (
          <button
            key={`${suggestion.project_id ?? 0}-${suggestion.task_id ?? 0}-${index}`}
            type="button"
            className="suggestion"
            title={[suggestion.project_name, suggestion.task_name].filter(Boolean).join(" · ")}
            onClick={() => onPick?.(suggestion)}
          >
            <span className={`dot ${suggestion.confidence}`} aria-hidden="true" />
            <strong data-raw="">{suggestion.project_name ?? "—"}</strong>
            {suggestion.task_name && (
              <span className="muted">
                {" · "}
                <span data-raw="">{suggestion.task_name}</span>
              </span>
            )}
            {suggestion.source === "ai" && <span aria-hidden="true"> ✦</span>}
          </button>
        ))}
      </Row>
    </div>
  );
}

function StartTimerDialog({
  open,
  onClose,
  page,
  initial,
}: {
  open: boolean;
  onClose: () => void;
  page: TimerPage;
  initial: Suggestion | null;
}) {
  const client = useQueryClient();
  const toast = useToast();
  const [prefill, setPrefill] = useState<Suggestion | null>(initial);
  const [formKey, setFormKey] = useState(0);
  const [projectId, setProjectId] = useState(initial?.project_id ? String(initial.project_id) : "");
  const tasks = useQuery({
    queryKey: ["dashboard", "tasks-for-project", projectId],
    queryFn: () => api.get<{ tasks: TimerPage["tasks"] }>(`/api/v1/timesheet/projects/${projectId}/tasks`),
    enabled: Boolean(projectId),
    retry: false,
  });
  const apply = (suggestion: Suggestion) => {
    setPrefill(suggestion);
    setProjectId(suggestion.project_id ? String(suggestion.project_id) : "");
    setFormKey((key) => key + 1);
  };
  const projectOptions = page.projects.map((p) => ({
    value: String(p.id),
    label: p.client_name ? `${p.name} (${p.client_name})` : p.name,
  }));
  if (prefill?.project_id && !projectOptions.some((option) => option.value === String(prefill.project_id))) {
    projectOptions.push({ value: String(prefill.project_id), label: prefill.project_name ?? t("Project") });
  }
  const taskOptions = (tasks.data?.tasks ?? []).filter((task) => !task.closed).map((task) => ({ value: String(task.id), label: task.name }));
  if (prefill?.task_id && prefill.project_id === Number(projectId) && !taskOptions.some((option) => option.value === String(prefill.task_id))) {
    taskOptions.push({ value: String(prefill.task_id), label: prefill.task_name ?? t("Task") });
  }
  const fields = [
    {
      name: "project_id",
      label: t("Project"),
      type: "choice" as const,
      options: [{ value: "", label: t("No project") }, ...projectOptions],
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
      options: [{ value: "", label: t("No task") }, ...taskOptions],
    },
    { name: "notes", label: t("Notes"), type: "textarea" as const, maxLength: 5000 },
    { name: "tags", label: t("Tags"), type: "tags" as const, suggestions: page.tags },
    {
      name: "start_time",
      label: t("Start time"),
      type: "text" as const,
      tip: t("Like 2026-03-04T09:30 in your time zone. Leave empty to start now."),
      placeholder: "2026-03-04T09:30",
    },
  ];
  const values = {
    project_id: prefill?.project_id ? String(prefill.project_id) : "",
    client_id: "",
    task_id: prefill?.task_id ? String(prefill.task_id) : "",
    notes: prefill?.notes ?? "",
    tags: prefill?.tags ? prefill.tags.split(",").map((tag) => tag.trim()).filter(Boolean) : [],
    start_time: "",
  };
  const submit = async (formValues: Values) => {
    const tags = Array.isArray(formValues.tags) ? (formValues.tags as string[]) : [];
    const reply = await api.post<StartReply>(`${timerApi}/start`, {
      project_id: formValues.project_id ? Number(formValues.project_id) : null,
      client_id: formValues.client_id ? Number(formValues.client_id) : null,
      task_id: formValues.task_id ? Number(formValues.task_id) : null,
      notes: formValues.notes ? String(formValues.notes) : null,
      start_time_override: formValues.start_time ? String(formValues.start_time) : null,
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
      <Stack gap="small">
        <Suggestions onPick={apply} />
        <Form
          key={formKey}
          fields={fields}
          values={values}
          submitLabel={t("Start Timer")}
          cancelLabel={t("Cancel")}
          onCancel={onClose}
          onChange={(next) => {
            const nextProject = String(next.project_id ?? "");
            if (nextProject !== projectId) setProjectId(nextProject);
          }}
          onSubmit={submit}
        />
      </Stack>
    </Dialog>
  );
}

function TimerHero() {
  const client = useQueryClient();
  const toast = useToast();
  const page = useTimerPage();
  const overview = useOverview();
  const [dialogOpen, setDialogOpen] = useState(false);
  const [prefill, setPrefill] = useState<Suggestion | null>(null);
  const status = page.data?.status;
  const timer = status?.active ? status.timer ?? null : null;
  const paused = Boolean(timer?.paused);
  const now = useNow(Boolean(timer) && !paused);
  const elapsed = timer
    ? (timer.current_duration ?? 0) + (paused ? 0 : Math.max(0, Math.floor((now - (page.dataUpdatedAt || now)) / 1000)))
    : 0;
  const openStart = (suggestion: Suggestion | null) => {
    setPrefill(suggestion);
    setDialogOpen(true);
  };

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
    <Card
      title={t("Timer")}
      actions={
        <HelpBox
          title={t("Time Entry Help")}
          points={[
            t("Choose a project and press Start to run a timer."),
            t("To add time later, fill in the form."),
            t("Add several days at once with bulk entry."),
            t("Write a note so you remember what you did."),
          ]}
        />
      }
    >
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
                <Suggestions onPick={(suggestion) => openStart(suggestion)} />
                <Row>
                  <Button variant="primary" onClick={() => openStart(null)}>{t("Start Timer")}</Button>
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
      {dialogOpen && page.data && (
        <StartTimerDialog open={dialogOpen} onClose={() => setDialogOpen(false)} page={page.data} initial={prefill} />
      )}
    </Card>
  );
}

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

function canEditLayout(): boolean {
  if (typeof window.matchMedia !== "function") return true;
  return window.matchMedia("(min-width: 1024px)").matches;
}

export default function Dashboard() {
  const client = useQueryClient();
  const toast = useToast();
  const me = useMe();
  const prefs = usePreferences();
  const overview = useOverview();
  const widgets = useWidgets("dashboard");
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState<GridCell[]>([]);
  const [dirty, setDirty] = useState(false);
  const [narrowHint, setNarrowHint] = useState(false);
  const [addOpen, setAddOpen] = useState(false);
  const [askCancel, setAskCancel] = useState(false);
  const [askReset, setAskReset] = useState(false);
  const [saveError, setSaveError] = useState("");
  const [saving, setSaving] = useState(false);
  const [tourOpen, setTourOpen] = useState(false);
  const editBar = useRef<HTMLDivElement>(null);
  const layout = prefs.data ? layoutCells(prefs.data, widgets) : [];
  const cells = editing ? draft : layout;
  const labelOf = (id: string) => {
    const widget = widgets.find((item) => item.id === id);
    return widget ? t(widget.label) : id;
  };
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
  const startEdit = () => {
    if (!canEditLayout()) {
      setNarrowHint(true);
      return;
    }
    setNarrowHint(false);
    setDraft(layoutCells(prefs.data ?? { widget_ids: [], widget_order: [], grid: [] }, widgets));
    setDirty(false);
    setSaveError("");
    setAddOpen(false);
    setEditing(true);
  };
  const stopEdit = () => {
    setEditing(false);
    setDirty(false);
    setAddOpen(false);
    setSaveError("");
    setAskCancel(false);
    setAskReset(false);
  };
  const requestCancel = () => {
    if (dirty) setAskCancel(true);
    else stopEdit();
  };
  const onLayout = (next: GridCell[]) => {
    setDraft(next);
    setDirty(true);
  };
  const removeWidget = (id: string) => {
    setDraft((old) => old.filter((cell) => cell.id !== id));
    setDirty(true);
  };
  const addWidget = (id: string) => {
    setDraft((old) => (old.some((cell) => cell.id === id) ? old : [...old, newCellFor(id, old)]));
    setDirty(true);
    setAddOpen(false);
  };
  const save = async () => {
    if (saving) return;
    if (!draft.length) {
      setSaveError(t("Select at least one widget."));
      return;
    }
    setSaving(true);
    setSaveError("");
    try {
      const grid = draft.map((cell) => ({
        id: widgetToPrefId(cell.id),
        x: cell.x,
        y: cell.y,
        w: cell.w,
        h: cell.h,
      }));
      const reply = await api.post<PreferencesReply>(`${dashboardApi}/preferences`, { grid });
      client.setQueryData(["dashboard", "preferences"], reply);
      await client.invalidateQueries({ queryKey: ["dashboard", "preferences"] });
      toast(t("Dashboard layout saved"));
      stopEdit();
    } catch (error) {
      setSaveError((error as Error).message);
    } finally {
      setSaving(false);
    }
  };
  const reset = async () => {
    try {
      const reply = await api.post<PreferencesReply>(`${dashboardApi}/preferences`, { reset: true });
      client.setQueryData(["dashboard", "preferences"], reply);
      await client.invalidateQueries({ queryKey: ["dashboard", "preferences"] });
      toast(t("Dashboard layout reset"));
      stopEdit();
    } catch (error) {
      toast((error as Error).message, { tone: "bad" });
    }
  };
  useEffect(() => {
    if (!editing) return;
    const onKey = (event: KeyboardEvent) => {
      if (askCancel || askReset) return;
      if (event.key === "Escape") {
        event.preventDefault();
        requestCancel();
      } else if ((event.key === "s" || event.key === "S") && (event.metaKey || event.ctrlKey)) {
        event.preventDefault();
        void save();
      }
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  });
  const hidden = widgets.filter((widget) => !draft.some((cell) => cell.id === widget.id));
  const overdue = overview.data?.overdue_invoices;
  return (
    <Stack gap="large">
      <PageHead
        title={t("Dashboard")}
        sub={t("Here's a quick overview of your work.")}
        actions={
          <Button aria-pressed={editing} onClick={() => (editing ? editBar.current?.scrollIntoView?.({ block: "nearest" }) : startEdit())}>
            {editing ? t("Editing…") : t("Customize layout")}
          </Button>
        }
      />
      <ErrorBox error={overview.error} retry={() => void overview.refetch()} />
      {narrowHint && (
        <p className="dashboard-narrow-hint" role="status">
          {t("Edit layout on a larger screen (desktop width).")}
        </p>
      )}
      {editing && (
        <Card>
          <div className="dashboard-edit-bar" ref={editBar} role="toolbar" aria-label={t("Dashboard layout")}>
            <div>
              <strong>{t("Editing layout")}</strong>
              <p className="dashboard-edit-hint">
                {t("Drag a header to move a box, or drag a side edge to resize it. With the keyboard, focus a box header and use the arrow keys to move; hold Shift to resize. Esc cancels.")}
              </p>
            </div>
            <Row>
              <Button small aria-expanded={addOpen} aria-controls="dashboard-add-widgets" onClick={() => setAddOpen((open) => !open)}>
                {t("Add")}
              </Button>
              <Button small onClick={() => setAskReset(true)}>{t("Reset")}</Button>
              <Button small onClick={requestCancel}>{t("Cancel")}</Button>
              <Button small variant="primary" disabled={saving} onClick={() => void save()}>
                {saving ? t("Saving…") : dirty ? t("Save changes") : t("Save")}
              </Button>
            </Row>
            {saveError && <p className="error-text" role="alert">{saveError}</p>}
            {addOpen && (
              <div className="dashboard-add-panel" id="dashboard-add-widgets">
                <p className="muted">{t("Add a widget back to the dashboard")}</p>
                {hidden.length === 0 ? (
                  <p className="muted">{t("All widgets are on the dashboard.")}</p>
                ) : (
                  <Row>
                    {hidden.map((widget) => (
                      <Button key={widget.id} small onClick={() => addWidget(widget.id)}>
                        {t("Add {name}", { name: t(widget.label) })}
                      </Button>
                    ))}
                  </Row>
                )}
              </div>
            )}
          </div>
        </Card>
      )}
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
      {prefs.isPending ? (
        <Loading />
      ) : prefs.error ? (
        <ErrorBox error={prefs.error} retry={() => void prefs.refetch()} />
      ) : (
        <GridBoard
          cells={cells}
          editing={editing}
          labelOf={labelOf}
          minOf={sizeOf}
          render={(id) => {
            const widget = widgets.find((item) => item.id === id);
            return widget ? <widget.component /> : null;
          }}
          onRemove={removeWidget}
          onLayout={onLayout}
        />
      )}
      <Dialog
        open={askCancel}
        title={t("Discard layout changes?")}
        onClose={() => setAskCancel(false)}
        actions={
          <>
            <Button onClick={() => setAskCancel(false)}>{t("Keep editing")}</Button>
            <Button variant="danger" onClick={stopEdit}>{t("Discard")}</Button>
          </>
        }
      >
        <p>{t("Your changes to the dashboard layout are not saved.")}</p>
      </Dialog>
      <Dialog
        open={askReset}
        title={t("Reset dashboard layout to defaults?")}
        onClose={() => setAskReset(false)}
        actions={
          <>
            <Button onClick={() => setAskReset(false)}>{t("Cancel")}</Button>
            <Button variant="danger" onClick={() => void reset()}>{t("Reset")}</Button>
          </>
        }
      >
        <p>{t("The dashboard shows every widget in its default order again.")}</p>
      </Dialog>
      <ProductTour open={tourOpen} onClose={finishTour} />
    </Stack>
  );
}
