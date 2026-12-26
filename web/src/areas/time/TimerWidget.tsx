// The running timer in the top bar: elapsed time, Pause or Resume, Stop, the idle "Still working?"
// prompt, and the running time in the browser tab title (plan line 15).
import { useEffect, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "react-router";
import { api, Button, Dialog, t, useToast } from "../../kit";
import { clock, invalidateTimer, showNotice, useNow, type SaveNotice } from "./parts.tsx";

interface TimerInfo {
  id: number;
  project_name?: string | null;
  project_id?: number | null;
  client_name?: string | null;
  start_time: string;
  current_duration?: number | null;
  paused?: boolean;
  paused_at?: string | null;
  idle_notified?: boolean;
  idle_notified_at?: string | null;
  needs_review?: boolean;
  idle_flagged_at?: string | null;
}

interface TimerStatus {
  active: boolean;
  timer?: TimerInfo | null;
  idle_timeout_minutes?: number;
  idle_unanswered_action?: string;
  idle_notified?: boolean;
  needs_review?: boolean;
}

export default function TimerWidget() {
  const client = useQueryClient();
  const toast = useToast();
  const query = useQuery({
    queryKey: ["timer-status"],
    queryFn: () => api.get<TimerStatus>("/api/v1/timer/status"),
    refetchInterval: 15_000,
    retry: false,
  });
  const timer = query.data?.active ? query.data.timer ?? null : null;
  const timerId = timer?.id ?? null;
  const paused = Boolean(timer?.paused);
  const now = useNow(Boolean(timer) && !paused);
  const [answered, setAnswered] = useState<string | null>(null);
  const [reviewDismissed, setReviewDismissed] = useState<string | null>(null);
  const lastBeat = useRef(0);
  const toastRef = useRef(toast);
  toastRef.current = toast;

  // Tell the server this person is still here while a timer runs (the idle job watches this).
  useEffect(() => {
    if (timerId === null || paused) return;
    const beat = () => {
      const ms = Date.now();
      if (ms - lastBeat.current < 60_000) return;
      lastBeat.current = ms;
      void api.post("/api/v1/timer/heartbeat").catch(() => {});
    };
    beat();
    const events: (keyof DocumentEventMap)[] = ["mousemove", "keydown", "scroll", "click", "touchstart"];
    events.forEach((name) => document.addEventListener(name, beat, { passive: true }));
    return () => events.forEach((name) => document.removeEventListener(name, beat));
  }, [timerId, paused]);

  const base = timer?.current_duration ?? 0;
  const elapsedSeconds = timer
    ? paused
      ? base
      : base + Math.max(0, Math.floor((now - query.dataUpdatedAt) / 1000))
    : 0;
  const label = timer?.project_name || timer?.client_name || t("Timer");

  // Plan line 15: the running time shows in the browser tab.
  useEffect(() => {
    if (timerId === null) return;
    document.title = `${clock(elapsedSeconds)} · ${label} — Time Will Bill`;
  }, [timerId, paused, elapsedSeconds, label]);
  const runningNow = timer !== null;
  useEffect(() => {
    if (!runningNow) return;
    return () => {
      document.title = "Time Will Bill";
    };
  }, [runningNow]);

  const act = async (path: string, body?: unknown) => {
    try {
      const reply = await api.post<{ notice?: SaveNotice | null }>(path, body);
      showNotice(toastRef.current, reply?.notice);
      await invalidateTimer(client);
      await query.refetch();
    } catch (e) {
      toastRef.current((e as Error).message, { tone: "bad" });
    }
  };

  if (!timer) {
    return (
      <Link to="/timer" className="icon-btn timer-start" aria-label={t("Start Timer")} title={t("Start Timer")}>
        <span aria-hidden="true">▶</span>
      </Link>
    );
  }

  const notifiedToken = timer.idle_notified_at ?? null;
  const showIdlePrompt = Boolean(timer.idle_notified) && notifiedToken !== null && answered !== notifiedToken;
  const flaggedToken = timer.idle_flagged_at ?? null;
  const showReview = Boolean(timer.needs_review) && !showIdlePrompt && flaggedToken !== reviewDismissed;

  const answerIdle = async (answer: "yes" | "stop" | "trim") => {
    setAnswered(notifiedToken);
    try {
      const reply = await api.post<{ already_resolved: boolean }>("/api/v1/timer/idle-response", { answer, notified_at: notifiedToken });
      if (!reply.already_resolved) {
        toast(answer === "yes" ? t("Great — the timer continues.") : t("Timer stopped."));
      }
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
    await invalidateTimer(client);
    await query.refetch();
  };

  const resolveReview = async (action: "trim" | "keep" | "continue") => {
    setReviewDismissed(flaggedToken);
    try {
      await api.post("/api/v1/timer/review", { action });
      toast(action === "continue" ? t("Great — the timer continues.") : t("Timer stopped."));
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
    await invalidateTimer(client);
    await query.refetch();
  };

  return (
    <div className="row timer-widget">
      <span className="timer-dot" data-paused={paused ? "true" : undefined} aria-hidden="true" />
      <Link to="/timer" className="timer-elapsed" data-raw="" title={label}>
        {clock(elapsedSeconds)}
      </Link>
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

      <Dialog
        open={showIdlePrompt}
        title={t("Still working?")}
        onClose={() => setAnswered(notifiedToken)}
        actions={
          <>
            <Button onClick={() => void answerIdle("yes")}>{t("Yes, I am working")}</Button>
            <Button onClick={() => void answerIdle("stop")}>{t("Stop now")}</Button>
            <Button variant="primary" onClick={() => void answerIdle("trim")}>{t("Trim idle time")}</Button>
          </>
        }
      >
        <p>
          {query.data?.idle_unanswered_action === "auto_stop"
            ? t("Your timer has been idle. Confirm you are still working or the timer will be stopped and the idle time kept.")
            : t("Your timer has been idle. Confirm you are still working or it will be flagged for review.")}
        </p>
      </Dialog>

      <Dialog
        open={showReview}
        title={t("Timer needs review")}
        onClose={() => setReviewDismissed(flaggedToken)}
        actions={
          <>
            <Button onClick={() => void resolveReview("continue")}>{t("I am still working")}</Button>
            <Button onClick={() => void resolveReview("keep")}>{t("Stop timer now")}</Button>
            <Button variant="primary" onClick={() => void resolveReview("trim")}>{t("Trim idle time")}</Button>
          </>
        }
      >
        <p>{t("We could not reach you while you were idle. Your timer kept running — trim it back to your last activity, stop it now, or keep working.")}</p>
      </Dialog>
    </div>
  );
}
