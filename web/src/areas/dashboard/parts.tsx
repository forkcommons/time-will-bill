// Pieces that the dashboard screens share: the data hooks, the timer types and small helpers.
import { useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { api, t, type ShownWidget } from "../../kit";
import type { GridCell } from "./GridBoard.tsx";
import type { DashboardOverview, PreferencesReply, ValueDashboard } from "./types/index.ts";

export const dashboardApi = "/api/v1/dashboard";
export const timerApi = "/api/v1/timer";

/** The old default widget order of the main dashboard. */
export const DEFAULT_WIDGET_ORDER = [
  "workday",
  "today_progress",
  "quick_start",
  "recent_entries",
  "insights",
  "quick_log",
  "weekly_goal",
  "tasks_due_today",
  "upcoming_deadlines",
  "time_by_project",
  "top_projects",
  "recent_activity",
  "support",
];

/** The widget id of another area for a preference id (the activity widget has a new id). */
export function prefToWidgetId(id: string): string {
  return id === "recent_activity" ? "activity_feed" : id;
}

/** The preference id for a widget id. */
export function widgetToPrefId(id: string): string {
  return id === "activity_feed" ? "recent_activity" : id;
}

/** The default freeform placement of the old program (12 columns). */
export const DEFAULT_GRID: GridCell[] = [
  { id: "workday", x: 0, y: 0, w: 12, h: 2 },
  { id: "today_progress", x: 0, y: 2, w: 8, h: 3 },
  { id: "quick_start", x: 8, y: 2, w: 4, h: 3 },
  { id: "recent_entries", x: 0, y: 5, w: 12, h: 5 },
  { id: "insights", x: 0, y: 10, w: 12, h: 6 },
  { id: "quick_log", x: 0, y: 16, w: 8, h: 5 },
  { id: "weekly_goal", x: 8, y: 16, w: 4, h: 4 },
  { id: "tasks_due_today", x: 8, y: 20, w: 4, h: 4 },
  { id: "upcoming_deadlines", x: 8, y: 24, w: 4, h: 4 },
  { id: "time_by_project", x: 0, y: 28, w: 8, h: 5 },
  { id: "top_projects", x: 0, y: 33, w: 8, h: 5 },
  { id: "recent_activity", x: 0, y: 38, w: 8, h: 5 },
  { id: "support", x: 8, y: 38, w: 4, h: 4 },
];

/** The smallest cell of each widget in the 12-column grid (old WIDGET_MIN_SIZE). */
export const GRID_MIN_SIZE: Record<string, { minW: number; minH: number }> = {
  workday: { minW: 4, minH: 2 },
  today_progress: { minW: 4, minH: 3 },
  quick_start: { minW: 3, minH: 3 },
  recent_entries: { minW: 6, minH: 4 },
  insights: { minW: 6, minH: 5 },
  quick_log: { minW: 4, minH: 4 },
  weekly_goal: { minW: 3, minH: 3 },
  tasks_due_today: { minW: 3, minH: 3 },
  upcoming_deadlines: { minW: 3, minH: 3 },
  time_by_project: { minW: 4, minH: 4 },
  top_projects: { minW: 4, minH: 4 },
  recent_activity: { minW: 4, minH: 4 },
  support: { minW: 3, minH: 3 },
};

export function sizeOf(widgetId: string): { minW: number; minH: number } {
  return GRID_MIN_SIZE[widgetToPrefId(widgetId)] ?? { minW: 3, minH: 3 };
}

/** The widgets of the dashboard that this person shows, in their reading order. */
export function visibleWidgetIds(prefs: PreferencesReply, widgets: ShownWidget[]): string[] {
  const wanted = (prefs.widget_order ?? []).map(prefToWidgetId);
  const isDefault = JSON.stringify(prefs.widget_ids) === JSON.stringify(DEFAULT_WIDGET_ORDER);
  const list: string[] = [];
  for (const id of wanted) {
    if (widgets.some((w) => w.id === id) && !list.includes(id)) list.push(id);
  }
  if (isDefault) {
    for (const widget of widgets) if (!list.includes(widget.id)) list.push(widget.id);
  }
  return list;
}

/** The cells of the grid for the visible widgets: saved places first, default places for the rest. */
export function layoutCells(prefs: PreferencesReply, widgets: ShownWidget[]): GridCell[] {
  const visible = visibleWidgetIds(prefs, widgets);
  const cells: GridCell[] = [];
  for (const item of prefs.grid ?? []) {
    const id = prefToWidgetId(item.id);
    if (!visible.includes(id) || cells.some((cell) => cell.id === id)) continue;
    cells.push({ id, x: item.x, y: item.y, w: item.w, h: item.h });
  }
  let bottom = cells.reduce((max, cell) => Math.max(max, cell.y + cell.h), 0);
  for (const id of visible) {
    if (cells.some((cell) => cell.id === id)) continue;
    const preset = DEFAULT_GRID.find((cell) => cell.id === widgetToPrefId(id));
    if (preset) {
      cells.push({ ...preset, id });
    } else {
      const size = sizeOf(id);
      const w = Math.max(size.minW, 4);
      const h = Math.max(size.minH, 3);
      cells.push({ id, x: 0, y: bottom, w, h });
      bottom += h;
    }
  }
  return cells;
}

/** The cell for a widget that is added back during edit. */
export function newCellFor(id: string, cells: GridCell[]): GridCell {
  const preset = DEFAULT_GRID.find((cell) => cell.id === widgetToPrefId(id));
  const size = sizeOf(id);
  const bottom = cells.reduce((max, cell) => Math.max(max, cell.y + cell.h), 0);
  if (preset) return { ...preset, id, y: bottom };
  return { id, x: 0, y: bottom, w: Math.max(size.minW, 4), h: Math.max(size.minH, 3) };
}

export interface TimerEntry {
  id: number;
  project_id?: number | null;
  project_name?: string | null;
  task_id?: number | null;
  task_name?: string | null;
  client_name?: string | null;
  start_time: string;
  current_duration?: number | null;
  duration_formatted?: string | null;
  paused?: boolean;
  paused_at?: string | null;
  break_seconds?: number;
  notes?: string | null;
  tags?: string | null;
}

export interface TimerStatus {
  active: boolean;
  timer?: TimerEntry | null;
  idle_timeout_minutes?: number;
  idle_unanswered_action?: string;
  idle_notified?: boolean;
  needs_review?: boolean;
}

export interface TimerPageProject {
  id: number;
  name: string;
  client_id?: number | null;
  client_name?: string | null;
  billable: boolean;
}

export interface TimerPageClient {
  id: number;
  name: string;
  billable: boolean;
}

export interface TimerPageTask {
  id: number;
  name: string;
  status: string;
  closed: boolean;
  billable: boolean;
}

export interface TimerPage {
  status: TimerStatus;
  projects: TimerPageProject[];
  clients: TimerPageClient[];
  tasks: TimerPageTask[];
  tags: string[];
}

export interface WeekComparison {
  current_week: { total_hours: number; by_day: { day: string; hours: number }[] };
  last_week: { total_hours: number; by_day: { day: string; hours: number }[] };
  change_percent: number | null;
}

export interface GamificationMe {
  badges: unknown[];
  points: number;
  streak: number;
}

export function useOverview() {
  return useQuery({
    queryKey: ["dashboard", "overview"],
    queryFn: () => api.get<DashboardOverview>(`${dashboardApi}/overview`),
  });
}

export function usePreferences() {
  return useQuery({
    queryKey: ["dashboard", "preferences"],
    queryFn: () => api.get<PreferencesReply>(`${dashboardApi}/preferences`),
  });
}

export function useTimerPage() {
  return useQuery({
    queryKey: ["dashboard", "timer-page"],
    queryFn: () => api.get<TimerPage>(`${timerApi}/page`),
    refetchInterval: 60_000,
  });
}

export function useValueDashboard() {
  return useQuery({
    queryKey: ["dashboard", "value"],
    queryFn: () => api.get<ValueDashboard>("/api/v1/stats/value-dashboard"),
  });
}

/** A ticking clock in milliseconds. */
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

/** Whole seconds as H:MM:SS. */
export function clock(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds));
  return `${String(Math.floor(s / 3600)).padStart(2, "0")}:${String(Math.floor((s % 3600) / 60)).padStart(2, "0")}:${String(s % 60).padStart(2, "0")}`;
}

export const shortDate = (date: string) => date.slice(5);

export function todayString(): string {
  return new Intl.DateTimeFormat("en-CA", { year: "numeric", month: "2-digit", day: "2-digit" }).format(new Date());
}

export function daysUntil(date: string, today: string): number {
  return Math.round((Date.parse(`${date.slice(0, 10)}T00:00:00Z`) - Date.parse(`${today}T00:00:00Z`)) / 86400000);
}

/** A short text for the due date of a deadline, in whole days. */
export function dueLabel(days: number): string {
  if (days <= 0) return t("Today");
  if (days === 1) return t("Tomorrow");
  return t("In {days} days", { days });
}
