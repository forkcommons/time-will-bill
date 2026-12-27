/**
 * MV3 background service worker for Time Will Bill.
 * Polls timer status, updates toolbar badge/icon, gates server heartbeats on OS
 * activity, and surfaces server-armed idle prompts without ever stopping the
 * timer locally.
 */

import {
  ApiClient,
  TwbApiError,
  elapsedSecondsFromTimer,
  formatBadgeText,
  type TimerRecord,
} from './lib/api';
import { queryIdleState, tryGetExtensionApi, type ExtensionApi } from './lib/browser';

export const ALARM_NAME = 'twb-timer-poll';
export const IDLE_STOP_ALARM = 'twb-idle-stop';
export const IDLE_NOTIFICATION_ID = 'twb-still-working';
export const NEEDS_REVIEW_NOTIFICATION_ID = 'twb-needs-review';
export const POLL_MINUTES = 0.5;
export const GRACE_MINUTES = 5;
export const DEFAULT_IDLE_TIMEOUT_MINUTES = 30;
export const MIN_IDLE_DETECTION_SECONDS = 15;

export const IDLE_ICONS: Record<number, string> = {
  16: 'icons/idle-16.png',
  32: 'icons/idle-32.png',
  48: 'icons/idle-48.png',
  128: 'icons/idle-128.png',
};

export const RUNNING_ICONS: Record<number, string> = {
  16: 'icons/running-16.png',
  32: 'icons/running-32.png',
  48: 'icons/running-48.png',
  128: 'icons/running-128.png',
};

export interface RefreshResult {
  active: boolean;
  timer: TimerRecord | null;
  error?: string;
}

export function clampIdleTimeoutMinutes(value: unknown): number {
  const n = Number(value);
  if (!Number.isFinite(n) || n < 1) return DEFAULT_IDLE_TIMEOUT_MINUTES;
  return Math.min(480, Math.floor(n));
}

export function normalizeUnansweredAction(value: unknown): 'auto_stop' | 'review' {
  const normalized = typeof value === 'string' ? value.trim().toLowerCase() : 'review';
  return normalized === 'auto_stop' ? 'auto_stop' : 'review';
}

export function createBackgroundController(api: ExtensionApi, fetchImpl?: typeof fetch) {
  async function getCredentials(): Promise<{ serverUrl: string; apiToken: string; loggedOut: boolean }> {
    const data = await api.storage.local.get(['server_url', 'api_token', 'logged_out']);
    return {
      serverUrl: typeof data.server_url === 'string' ? data.server_url : '',
      apiToken: typeof data.api_token === 'string' ? data.api_token : '',
      loggedOut: Boolean(data.logged_out),
    };
  }

  async function setTimerCache(payload: Record<string, unknown>): Promise<void> {
    await api.storage.local.set({
      last_timer_status: payload,
      last_timer_poll_at: Date.now(),
    });
  }

  function setIdleUi(): void {
    api.action.setBadgeText({ text: '' });
    api.action.setIcon({ path: IDLE_ICONS });
    api.action.setTitle({ title: 'Time Will Bill — idle' });
  }

  function setRunningUi(timer: TimerRecord): void {
    const seconds = elapsedSecondsFromTimer(timer);
    const badge = formatBadgeText(seconds);
    api.action.setBadgeBackgroundColor({ color: '#c2410c' });
    api.action.setBadgeText({ text: badge });
    api.action.setIcon({ path: RUNNING_ICONS });
    const project = timer.project_name ?? timer.project ?? 'Timer';
    const task = timer.task_name ?? timer.task;
    api.action.setTitle({ title: `Time Will Bill — ${project}${task ? ` / ${task}` : ''}` });
  }

  async function applyIdleDetectionInterval(idleTimeoutMinutes: unknown): Promise<void> {
    const minutes = clampIdleTimeoutMinutes(idleTimeoutMinutes);
    const seconds = Math.max(MIN_IDLE_DETECTION_SECONDS, minutes * 60);
    try {
      api.idle.setDetectionInterval(seconds);
      await api.storage.local.set({ idle_timeout_minutes: minutes });
    } catch {
      // Ignore if host browser restricts detection interval changes.
    }
  }

  async function clearIdleGraceState(): Promise<void> {
    try {
      await api.alarms.clear(IDLE_STOP_ALARM);
    } catch {
      // ignore
    }
    try {
      await api.notifications.clear(IDLE_NOTIFICATION_ID);
    } catch {
      // ignore
    }
    await api.storage.local.remove(['idle_grace_stop_at', 'idle_grace_active', 'idle_prompt_token']);
  }

  let refreshInFlight: Promise<RefreshResult> | null = null;

  async function safeNotify(id: string, title: string, message: string, withButtons: boolean): Promise<void> {
    if (withButtons) {
      try {
        await api.notifications.create(id, {
          type: 'basic',
          iconUrl: 'icons/running-128.png',
          title,
          message,
          priority: 2,
          requireInteraction: true,
          buttons: [{ title: 'Yes, still working' }, { title: 'No, stop timer' }],
        });
        return;
      } catch {
        // Firefox rejects `buttons` / `requireInteraction` on basic notifications; retry cleanly.
      }
    }
    try {
      await api.notifications.create(id, {
        type: 'basic',
        iconUrl: 'icons/running-128.png',
        title,
        message,
        priority: 2,
      });
    } catch {
      // Notification permissions may be restricted in some environments.
    }
  }

  async function beginIdleGrace(idleNotifiedAt: string | null): Promise<void> {
    const stored = await api.storage.local.get(['last_timer_status', 'idle_grace_active', 'idle_prompt_token']);
    const status = stored.last_timer_status as { active?: boolean; timer?: TimerRecord | null } | undefined;
    if (!status?.active || !status.timer) return;
    if (stored.idle_grace_active && stored.idle_prompt_token === idleNotifiedAt) return;

    await api.storage.local.set({
      idle_grace_active: true,
      idle_prompt_token: idleNotifiedAt,
    });

    api.alarms.create(IDLE_STOP_ALARM, { delayInMinutes: GRACE_MINUTES });
    await safeNotify(
      IDLE_NOTIFICATION_ID,
      'Still working?',
      `Answer within ${GRACE_MINUTES} minutes, or the server will resolve this timer at its next check.`,
      true,
    );
  }

  async function answerIdlePrompt(answer: 'yes' | 'stop' | 'trim'): Promise<void> {
    const creds = await getCredentials();
    const extra = await api.storage.local.get(['idle_prompt_token']);
    const token = typeof extra.idle_prompt_token === 'string' ? extra.idle_prompt_token : null;
    await clearIdleGraceState();

    if (!creds.serverUrl || !creds.apiToken || creds.loggedOut) return;

    const client = new ApiClient(creds.serverUrl, creds.apiToken, { fetchImpl });
    try {
      await client.idleResponse(answer, token);
    } catch {
      // Server remains authoritative; refresh below reconciles state.
    }
    await refreshTimerStatus(true);
  }

  async function sendServerHeartbeat(): Promise<void> {
    const creds = await getCredentials();
    const stored = await api.storage.local.get(['last_timer_status', 'idle_grace_active']);
    const status = stored.last_timer_status as
      | {
          active?: boolean;
          idle_notified?: boolean;
          needs_review?: boolean;
          timer?: TimerRecord | null;
        }
      | undefined;
    if (!creds.serverUrl || !creds.apiToken || creds.loggedOut || !status?.active) return;
    if (status.timer?.paused || status.timer?.paused_at) return;
    if (status.idle_notified || status.timer?.idle_notified) return;
    if (status.needs_review || status.timer?.needs_review) return;
    if (stored.idle_grace_active) return;

    const client = new ApiClient(creds.serverUrl, creds.apiToken, { fetchImpl });
    try {
      await client.sendHeartbeat();
    } catch {
      // Transient heartbeat failure will retry on next poll.
    }
  }

  async function notifyNeedsReview(timer: TimerRecord): Promise<void> {
    const stored = await api.storage.local.get(['needs_review_notified_for']);
    if (stored.needs_review_notified_for && stored.needs_review_notified_for === timer.id) return;
    await api.storage.local.set({ needs_review_notified_for: timer.id });
    await safeNotify(
      NEEDS_REVIEW_NOTIFICATION_ID,
      'Timer needs review',
      'You were idle and did not answer. Your timer kept running — open Time Will Bill to trim idle time or stop it.',
      false,
    );
  }

  async function runRefresh(force: boolean): Promise<RefreshResult> {
    const creds = await getCredentials();
    if (!creds.serverUrl || !creds.apiToken || creds.loggedOut) {
      setIdleUi();
      await clearIdleGraceState();
      await setTimerCache({
        active: false,
        timer: null,
        error: creds.loggedOut ? 'logged_out' : 'not_configured',
      });
      return { active: false, timer: null };
    }

    const client = new ApiClient(creds.serverUrl, creds.apiToken, { fetchImpl });
    try {
      const status = await client.getTimerStatus();
      const active = Boolean(status.active && status.timer);
      const idleTimeoutMinutes = clampIdleTimeoutMinutes(status.idle_timeout_minutes);
      const idleUnansweredAction = normalizeUnansweredAction(status.idle_unanswered_action);
      await applyIdleDetectionInterval(idleTimeoutMinutes);
      await api.storage.local.set({ idle_unanswered_action: idleUnansweredAction });

      if (active && status.timer) {
        setRunningUi(status.timer);
        const paused = Boolean(status.timer.paused || status.timer.paused_at);
        const idleNotified = Boolean(status.idle_notified || status.timer.idle_notified);
        const needsReview = Boolean(status.needs_review || status.timer.needs_review);
        await setTimerCache({
          active,
          timer: status.timer,
          idle_timeout_minutes: idleTimeoutMinutes,
          idle_unanswered_action: idleUnansweredAction,
          idle_notified: idleNotified,
          needs_review: needsReview,
          error: null,
          force,
        });
        if (idleNotified && !needsReview && !paused) {
          await beginIdleGrace(status.timer.idle_notified_at ?? null);
        } else {
          await clearIdleGraceState();
        }
        if (needsReview) {
          await notifyNeedsReview(status.timer);
        }
        if (!paused && !idleNotified && !needsReview) {
          const idleState = await queryIdleState(api, MIN_IDLE_DETECTION_SECONDS);
          if (idleState === 'active') {
            try {
              await client.sendHeartbeat();
            } catch {
              // ignore transient heartbeat errors
            }
          }
        }
      } else {
        setIdleUi();
        await clearIdleGraceState();
        await setTimerCache({
          active: false,
          timer: null,
          idle_timeout_minutes: idleTimeoutMinutes,
          idle_unanswered_action: idleUnansweredAction,
          idle_notified: false,
          needs_review: false,
          error: null,
          force,
        });
      }
      return { active, timer: status.timer ?? null };
    } catch (error) {
      if (error instanceof TwbApiError && error.status === 401) {
        await api.storage.local.set({ logged_out: true });
        setIdleUi();
        await clearIdleGraceState();
        await setTimerCache({ active: false, timer: null, error: 'unauthorized' });
        return { active: false, timer: null, error: 'unauthorized' };
      }
      const message = error instanceof Error ? error.message : 'poll_failed';
      const existing = await api.storage.local.get(['last_timer_status']);
      const prev = (existing.last_timer_status ?? {}) as Record<string, unknown>;
      await api.storage.local.set({
        last_timer_status: { ...prev, error: message },
        last_timer_poll_at: Date.now(),
      });
      return { active: false, timer: null, error: message };
    }
  }

  function refreshTimerStatus(force = false): Promise<RefreshResult> {
    if (refreshInFlight) return refreshInFlight;
    refreshInFlight = runRefresh(force).finally(() => {
      refreshInFlight = null;
    });
    return refreshInFlight;
  }

  async function ensureAlarm(): Promise<void> {
    const existing = await api.alarms.get(ALARM_NAME);
    if (!existing) {
      api.alarms.create(ALARM_NAME, { periodInMinutes: POLL_MINUTES });
    }
  }

  function registerListeners(): void {
    api.runtime.onInstalled.addListener(() => {
      void ensureAlarm();
      void refreshTimerStatus(true);
    });

    api.runtime.onStartup.addListener(() => {
      void ensureAlarm();
      void refreshTimerStatus(true);
    });

    api.alarms.onAlarm.addListener((alarm) => {
      if (alarm.name === ALARM_NAME) {
        void refreshTimerStatus();
        return;
      }
      if (alarm.name === IDLE_STOP_ALARM) {
        void clearIdleGraceState().then(() => refreshTimerStatus(true));
      }
    });

    api.storage.onChanged.addListener((changes, area) => {
      if (area !== 'local') return;
      if (changes.server_url || changes.api_token || changes.logged_out) {
        void refreshTimerStatus(true);
      }
    });

    api.runtime.onMessage.addListener((message, _sender, sendResponse) => {
      const msg = message as { type?: string; answer?: 'yes' | 'stop' | 'trim' } | null;
      if (msg?.type === 'refresh_timer') {
        void refreshTimerStatus(true)
          .then((result) => sendResponse({ ok: true, ...result }))
          .catch((error: unknown) =>
            sendResponse({ ok: false, error: error instanceof Error ? error.message : 'failed' }),
          );
        return true;
      }
      if (msg?.type === 'idle_response' && msg.answer) {
        void answerIdlePrompt(msg.answer)
          .then(() => sendResponse({ ok: true }))
          .catch((error: unknown) =>
            sendResponse({ ok: false, error: error instanceof Error ? error.message : 'failed' }),
          );
        return true;
      }
      if (msg?.type === 'ensure_alarm') {
        void ensureAlarm().then(() => sendResponse({ ok: true }));
        return true;
      }
      return false;
    });

    api.runtime.onConnect.addListener((port) => {
      if (port.name !== 'popup-keepalive') return;
      const intervalId = setInterval(() => {
        void refreshTimerStatus();
      }, 15_000);
      port.onDisconnect.addListener(() => {
        clearInterval(intervalId);
      });
    });

    api.idle.onStateChanged.addListener((newState) => {
      if (newState === 'active') {
        // Never silently clear a server-armed idle prompt or needs_review flag on mouse move.
        // Only send a heartbeat when the timer is actively running and unflagged.
        void sendServerHeartbeat();
      }
    });

    api.notifications.onButtonClicked.addListener((notificationId, buttonIndex) => {
      if (notificationId !== IDLE_NOTIFICATION_ID) return;
      if (buttonIndex === 0) void answerIdlePrompt('yes');
      else if (buttonIndex === 1) void answerIdlePrompt('stop');
    });

    api.notifications.onClicked.addListener((notificationId) => {
      if (notificationId === NEEDS_REVIEW_NOTIFICATION_ID || notificationId === IDLE_NOTIFICATION_ID) {
        void getCredentials().then((creds) => {
          if (creds.serverUrl) void api.tabs.create({ url: creds.serverUrl });
        });
      }
    });
  }

  return {
    getCredentials,
    beginIdleGrace,
    clearIdleGraceState,
    answerIdlePrompt,
    sendServerHeartbeat,
    notifyNeedsReview,
    refreshTimerStatus,
    ensureAlarm,
    registerListeners,
  };
}

const runtimeApi = tryGetExtensionApi();
const isPopupOrOptionsPage =
  typeof document !== 'undefined' &&
  (document.getElementById('running-view') !== null || document.getElementById('login-btn') !== null);
if (runtimeApi && !isPopupOrOptionsPage) {
  const controller = createBackgroundController(runtimeApi);
  controller.registerListeners();
  void controller.ensureAlarm();
  void controller.refreshTimerStatus(true);
}
