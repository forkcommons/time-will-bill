// Shared pieces of the time screens.
import { useEffect, useState, type KeyboardEvent } from "react";
import { useQuery } from "@tanstack/react-query";
import { api, Badge, Button, Card, Dialog, ErrorBox, Stack, t, useMe, useSettings, useToast, type Tone } from "../../kit";
import type { Entry } from "./types/index.ts";

export const entriesApi = "/api/v1/time-entries";
export const timesheetApi = "/api/v1/timesheet";
export const timerApi = "/api/v1/timer";

/** Whole seconds as H:MM:SS. */
export function clock(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds));
  return `${String(Math.floor(s / 3600)).padStart(2, "0")}:${String(Math.floor((s % 3600) / 60)).padStart(2, "0")}:${String(s % 60).padStart(2, "0")}`;
}

/** Whole seconds as H:MM (the way the timesheet shows hours). */
export function hm(seconds: number): string {
  const minutes = Math.floor((Math.max(0, seconds) + 30) / 60);
  return `${Math.floor(minutes / 60)}:${String(minutes % 60).padStart(2, "0")}`;
}

/** A ticking clock for running timers; `active` stops the interval. */
export function useNow(active = true): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!active) return;
    setNow(Date.now());
    const id = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, [active]);
  return now;
}

/** The wall clock of an instant in the person's time zone, as a date and a time input text. */
export function localParts(instant: string, timeZone?: string | null): { date: string; time: string } {
  const when = new Date(instant);
  if (Number.isNaN(when.getTime())) return { date: "", time: "" };
  const parts = new Intl.DateTimeFormat("en-CA", {
    timeZone: timeZone || undefined,
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    hourCycle: "h23",
  }).formatToParts(when);
  const get = (type: string) => parts.find((p) => p.type === type)?.value ?? "";
  const hour = get("hour") === "24" ? "00" : get("hour");
  return { date: `${get("year")}-${get("month")}-${get("day")}`, time: `${hour}:${get("minute")}` };
}

/** Today in the person's time zone. */
export function todayIn(timeZone?: string | null): string {
  return new Intl.DateTimeFormat("en-CA", { timeZone: timeZone || undefined, year: "numeric", month: "2-digit", day: "2-digit" }).format(new Date());
}

export function addDays(date: string, days: number): string {
  return new Date(Date.parse(`${date.slice(0, 10)}T00:00:00Z`) + days * 86400000).toISOString().slice(0, 10);
}

/** Monday of the week of a day. */
export function mondayOf(date: string): string {
  const day = new Date(`${date.slice(0, 10)}T00:00:00Z`).getUTCDay();
  return addDays(date, -((day + 6) % 7));
}

const WEEKDAYS_SHORT = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const WEEKDAYS_LONG = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MONTHS_SHORT = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

export function weekdayName(date: string): string {
  return t(WEEKDAYS_SHORT[new Date(`${date.slice(0, 10)}T00:00:00Z`).getUTCDay()] ?? "Mon");
}

export function dayName(date: string): string {
  const when = new Date(`${date.slice(0, 10)}T00:00:00Z`);
  const month = t(MONTHS_SHORT[when.getUTCMonth()] ?? "Jan");
  return `${t(WEEKDAYS_LONG[when.getUTCDay()] ?? "Monday")} ${when.getUTCDate()} ${month}`;
}

/** Add whole seconds to a local date and time without a time zone (keeps the wall clock). */
export function addSecondsLocal(date: string, time: string, seconds: number): { date: string; time: string } {
  const base = Date.parse(`${date}T${time}:00Z`);
  if (Number.isNaN(base)) return { date, time };
  const next = new Date(base + seconds * 1000);
  return { date: next.toISOString().slice(0, 10), time: next.toISOString().slice(11, 16) };
}

export function entryTitle(entry: Entry): string {
  return entry.project || entry.client || t("No project");
}

/** The overwork note a save returns: shown as a message after the save. */
export interface SaveNotice {
  level: string;
  text: string;
}

export function showNotice(toast: (text: string, options?: { tone?: "good" | "bad" }) => void, notice?: SaveNotice | null): void {
  if (notice?.text) toast(notice.text, { tone: notice.level === "long_day" ? "bad" : "good" });
}

/** A budget warning the budgets area gives for an entry that is about to be saved. */
export interface BudgetWarning {
  scope: string;
  scope_id: number;
  unit: string;
  level: string;
  percentage: number;
  message: string;
}

export function showBudgetWarnings(
  toast: (text: string, options?: { tone?: "good" | "bad" }) => void,
  warnings?: BudgetWarning[] | null,
): void {
  for (const warning of warnings ?? []) toast(warning.message, { tone: "bad" });
}

/** One suggestion of `GET /api/ai/suggest` (the old time entry suggestions). */
export interface AiSuggestion {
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

/** The "Suggested for you" chips of the timer and manual entry screens, when the AI helper is on. */
export function AiSuggestions({ onPick }: { onPick: (suggestion: AiSuggestion) => void }) {
  const me = useMe();
  const enabled = me.settings.ai_enabled === true || me.settings.ai_enabled === "true";
  const [nonce, setNonce] = useState(0);
  const [rich, setRich] = useState(false);
  const query = useQuery({
    queryKey: ["ai", "suggest", nonce, rich],
    queryFn: () => api.get<{ ok: boolean; suggestions: AiSuggestion[] }>("/api/ai/suggest", rich ? { rich: "yes" } : undefined),
    enabled,
    retry: false,
  });
  if (!enabled) return null;
  const list = query.data?.suggestions ?? [];
  if (!list.length) return null;
  const refresh = () => {
    setRich(true);
    setNonce((n) => n + 1);
  };
  return (
    <Card
      title={t("Suggested for you")}
      actions={
        <Button small onClick={refresh}>
          {t("Refresh suggestions")}
        </Button>
      }
    >
      <div className="row" role="group" aria-label={t("Suggested for you")}>
        {list.map((suggestion, index) => {
          const label = [suggestion.project_name, suggestion.task_name].filter(Boolean).join(" · ") || suggestion.notes || t("Suggestion");
          return (
            <Button key={`${suggestion.project_id ?? 0}-${suggestion.task_id ?? 0}-${index}`} small onClick={() => onPick(suggestion)}>
              {label}
              {suggestion.source === "ai" ? " ✦" : ""}
            </Button>
          );
        })}
      </div>
    </Card>
  );
}

export function overworkLabel(level: string | null, dayLabel: string): string | null {
  if (level === "long_day") return t("Long day — more than 12 hours on {day}. Take a proper break.", { day: dayLabel });
  if (level === "overtime") return t("Overtime — more than a usual day on {day}.", { day: dayLabel });
  return null;
}

export function billingBadge(entry: Entry): { tone: Tone; label: string } {
  if (entry.paid) return { tone: "good", label: t("Paid") };
  if (!entry.billable) return { tone: "neutral", label: t("Non-billable") };
  return { tone: "info", label: t("Billable") };
}

export function StatusBadge({ entry }: { entry: Entry }) {
  const badge = billingBadge(entry);
  return (
    <span className="row">
      <Badge tone={badge.tone}>{badge.label}</Badge>
      {entry.is_active && <Badge tone="warn">{t("Running")}</Badge>}
      {entry.is_active && entry.paused && <Badge tone="warn">{t("Paused")}</Badge>}
    </span>
  );
}

/** Click-to-edit text that saves on Enter or when leaving the box; Escape cancels. */
export function InlineEdit({ value, label, onSave, multiline = false, display }: {
  value: string;
  label: string;
  onSave: (next: string) => Promise<unknown>;
  multiline?: boolean;
  display?: string;
}) {
  const toast = useToast();
  const [editing, setEditing] = useState(false);
  const [text, setText] = useState(value);
  const [busy, setBusy] = useState(false);
  useEffect(() => setText(value), [value]);
  const save = async () => {
    if (busy) return;
    if (text.trim() === value.trim()) {
      setEditing(false);
      return;
    }
    setBusy(true);
    try {
      await onSave(text.trim());
      setEditing(false);
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    } finally {
      setBusy(false);
    }
  };
  const shown = display ?? (value || t("Add"));
  if (!editing) {
    return (
      <button type="button" className="link-btn" aria-label={`${label}: ${shown}`} title={t("Click to edit")} onClick={() => setEditing(true)}>
        {shown}
      </button>
    );
  }
  const common = {
    "aria-label": label,
    value: text,
    autoFocus: true,
    onChange: (e: { target: { value: string } }) => setText(e.target.value),
    onBlur: () => void save(),
    onKeyDown: (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        setText(value);
        setEditing(false);
      } else if (e.key === "Enter" && (!multiline || !e.shiftKey)) {
        e.preventDefault();
        void save();
      }
    },
  };
  return multiline ? <textarea rows={2} {...common} /> : <input type="text" {...common} />;
}

/** A number of minutes text, e.g. "1:30", as seconds; null when wrong. */
export function parseDurationText(text: string): number | null {
  const value = text.trim();
  if (!value) return null;
  const colon = /^(\d{1,3}):([0-5]\d)$/.exec(value);
  if (colon) return Number(colon[1]) * 3600 + Number(colon[2]) * 60;
  const minutes = /^(\d{1,3})\s*m?$/.exec(value);
  if (minutes) return Number(minutes[1]) * 60;
  const hours = /^(\d{1,3})(?:[.,](\d{1,2}))?\s*h?$/i.exec(value.replace(/\s*h$/i, "h"));
  if (hours) {
    const whole = Number(hours[1]);
    const frac = Number((hours[2] ?? "").padEnd(2, "0"));
    return whole * 3600 + Math.round((frac / 100) * 3600);
  }
  return null;
}

/** The person's time zone as the screens write it. */
export function useTimeZone(): string | undefined {
  const settings = useSettings();
  return typeof settings.timezone === "string" ? settings.timezone : undefined;
}

export function invalidateTimer(client: { invalidateQueries: (args: { queryKey: string[] }) => Promise<void> }) {
  return Promise.all([
    client.invalidateQueries({ queryKey: ["timer-status"] }),
    client.invalidateQueries({ queryKey: ["timer-page"] }),
    client.invalidateQueries({ queryKey: ["time-entries"] }),
    client.invalidateQueries({ queryKey: ["timesheet"] }),
  ]);
}

/** The small Create Task window of the timesheet day and week entry: a name in the chosen project. */
export function NewTaskDialog({ open, projectId, onClose, onCreated }: {
  open: boolean;
  projectId: number | null;
  onClose: () => void;
  onCreated: (task: { id: number; name: string }) => void;
}) {
  const toast = useToast();
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const submit = async () => {
    if (!name.trim() || !projectId) return;
    setBusy(true);
    setError(null);
    try {
      const reply = await api.post<{ task?: { id: number; name: string }; id?: number; name?: string }>("/api/tasks/create", {
        name: name.trim(),
        project_id: projectId,
      });
      const task = reply.task ?? { id: Number(reply.id), name: String(reply.name ?? name.trim()) };
      toast(t("Task created"));
      setName("");
      onCreated(task);
      onClose();
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog
      open={open}
      title={t("Create Task")}
      onClose={() => {
        if (busy) return;
        setError(null);
        onClose();
      }}
      actions={
        <>
          <Button onClick={onClose}>{t("Cancel")}</Button>
          <Button variant="primary" disabled={busy || !name.trim() || !projectId} onClick={() => void submit()}>{t("Create Task")}</Button>
        </>
      }
    >
      <Stack gap="small">
        <ErrorBox error={error} />
        <label className="field">
          <span>{t("Task Name")}</span>
          <input type="text" value={name} autoFocus onChange={(e) => setName(e.target.value)} />
          <span className="help">{t("Tasks belong to a project. Other details can be filled later.")}</span>
        </label>
      </Stack>
    </Dialog>
  );
}

export { api, Button, t };
