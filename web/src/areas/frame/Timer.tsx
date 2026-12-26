// The running timer in the top bar: elapsed time, Pause or Resume, Stop.
import { useEffect, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "react-router";
import { api, t, useToast } from "../../kit";

interface TimerInfo {
  id: number;
  project_name?: string | null;
  project_id?: number | null;
  client_name?: string | null;
  start_time: string;
  current_duration?: number | null;
  paused?: boolean;
}

interface TimerStatus {
  active: boolean;
  timer?: TimerInfo | null;
}

function clock(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const sec = s % 60;
  return `${String(h).padStart(2, "0")}:${String(m).padStart(2, "0")}:${String(sec).padStart(2, "0")}`;
}

export default function Timer() {
  const client = useQueryClient();
  const toast = useToast();
  const [now, setNow] = useState(() => Date.now());
  const query = useQuery({
    queryKey: ["timer-status"],
    queryFn: () => api.get<TimerStatus>("/api/v1/timer/status"),
    refetchInterval: 30_000,
    retry: false,
  });
  const timer = query.data?.active ? query.data.timer : null;
  const paused = Boolean(timer?.paused);
  useEffect(() => {
    if (!timer || paused) return;
    const id = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, [timer, paused]);

  if (!timer) {
    return (
      <Link to="/#start-timer" className="icon-btn timer-start" aria-label={t("Start Timer")} title={t("Start Timer")}>
        <span aria-hidden="true">▶</span>
      </Link>
    );
  }

  const base = timer.current_duration ?? 0;
  const start = Date.parse(timer.start_time);
  const elapsed = paused
    ? base
    : timer.current_duration != null
      ? base + Math.max(0, Math.floor((now - query.dataUpdatedAt) / 1000))
      : Number.isFinite(start)
        ? Math.max(0, Math.floor((now - start) / 1000))
        : base;
  const label = timer.project_name || timer.client_name || t("Timer");

  const act = async (path: string) => {
    try {
      const reply = await api.post<{ notice?: { level?: string; text?: string } | null } | null>(path, {});
      const note = reply && typeof reply === "object" ? reply.notice : null;
      if (note?.text) toast(note.text, { tone: note.level === "long_day" ? "bad" : "good" });
      await client.invalidateQueries({ queryKey: ["timer-status"] });
      setNow(Date.now());
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };

  return (
    <div className="row timer-widget">
      <span className="timer-dot" data-paused={paused ? "true" : undefined} aria-hidden="true" />
      <span className="timer-elapsed" data-raw="" title={label}>{clock(elapsed)}</span>
      <button
        type="button"
        className="icon-btn timer-btn"
        aria-label={paused ? t("Resume") : t("Pause")}
        title={paused ? t("Resume") : t("Pause")}
        onClick={() => void act(paused ? "/api/v1/timer/resume" : "/api/v1/timer/pause")}
      >
        <span aria-hidden="true">{paused ? "▶" : "⏸"}</span>
      </button>
      <button
        type="button"
        className="icon-btn timer-btn"
        aria-label={t("Stop")}
        title={t("Stop")}
        onClick={() => void act("/api/v1/timer/stop")}
      >
        <span aria-hidden="true">■</span>
      </button>
    </div>
  );
}
