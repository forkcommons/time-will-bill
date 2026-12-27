/**
 * Periodic server synchronization & reconnect recovery engine.
 */

import { CONNECTION_STATE } from '../connection/connection_state';
import { classifyConnectionError } from '../connection/connection_manager';
import { evaluateNativeIdle, notifyNative, updateNativeTray } from '../shared/config';
import { formatElapsedClock, elapsedSeconds } from '../utils/format';
import { recordDiagnostic } from '../services/diagnostics';
import type { DesktopApiClient } from '../services/api';
import type { DesktopStore } from '../services/store';

export class SyncEngine {
  private handle: ReturnType<typeof setInterval> | null = null;
  private running = false;

  constructor(
    private readonly store: DesktopStore,
    private readonly getClient: () => DesktopApiClient | null,
  ) {}

  async syncOnce(): Promise<void> {
    if (this.running) return;
    const client = this.getClient();
    if (!client) {
      this.store.update({ connectionState: CONNECTION_STATE.NOT_CONFIGURED });
      return;
    }

    this.running = true;
    try {
      const status = await client.getTimerStatus();
      const active = Boolean(status.active && status.timer);
      const paused = Boolean(status.timer?.paused || status.timer?.paused_at);
      const idleNotified = Boolean(status.idle_notified || status.timer?.idle_notified);
      const needsReview = Boolean(status.needs_review || status.timer?.needs_review);
      const idleToken = status.timer?.idle_notified_at ?? null;
      const unansweredAction =
        status.idle_unanswered_action === 'auto_stop' ? 'auto_stop' : 'review';

      const prev = this.store.getState();
      const [projectsRes, tasksRes, entriesRes, expensesRes, invoicesRes] = await Promise.all([
        client.getProjects().catch(() => ({ projects: prev.projects })),
        client.getTasks().catch(() => ({ tasks: prev.tasks })),
        client.getTimeEntries().catch(() => ({ time_entries: prev.entries, items: prev.entries })),
        client.getExpenses().catch(() => ({ expenses: prev.expenses, items: prev.expenses })),
        client.getInvoices().catch(() => ({ invoices: prev.invoices, items: prev.invoices })),
      ]);

      this.store.update({
        connectionState: CONNECTION_STATE.CONNECTED,
        connectionError: null,
        timerActive: active,
        timerPaused: paused,
        timer: status.timer,
        idlePromptToken: idleNotified && !needsReview ? idleToken : null,
        idleUnansweredAction: unansweredAction,
        needsReview,
        projects: projectsRes.projects ?? [],
        tasks: tasksRes.tasks ?? [],
        entries: entriesRes.time_entries ?? entriesRes.items ?? [],
        expenses: expensesRes.expenses ?? expensesRes.items ?? [],
        invoices: invoicesRes.invoices ?? invoicesRes.items ?? [],
        lastSyncAt: new Date().toISOString(),
      });

      const label = active && status.timer ? formatElapsedClock(elapsedSeconds(status.timer)) : '';
      await updateNativeTray({ running: active, paused, elapsedLabel: label }).catch(() => undefined);

      const nativeIdle = await evaluateNativeIdle({
        active,
        paused,
        timer_id: status.timer?.id ?? null,
        idle_timeout_minutes: status.idle_timeout_minutes,
        idle_unanswered_action: status.idle_unanswered_action,
        idle_notified: idleNotified,
        idle_notified_at: idleToken,
        needs_review: needsReview,
      }).catch(() => null);

      if (nativeIdle?.event.kind === 'show_prompt') {
        await notifyNative(
          'Still working?',
          'The server flagged your timer as idle. Choose whether to keep or stop it.',
        );
      } else if (nativeIdle?.event.kind === 'needs_review') {
        await notifyNative(
          'Timer needs review',
          'You were idle and did not answer. Open Time Will Bill to trim or stop it.',
        );
      }

      if (nativeIdle?.sendHeartbeat && !paused && !idleNotified && !needsReview) {
        await client.sendHeartbeat().catch(() => undefined);
      }
    } catch (error) {
      const classified = classifyConnectionError(error);
      recordDiagnostic('warn', 'sync', classified.message);
      this.store.update({
        connectionState: classified.state,
        connectionError: classified.message,
      });
    } finally {
      this.running = false;
    }
  }

  start(intervalMs = 30_000): void {
    if (this.handle) return;
    void this.syncOnce();
    this.handle = setInterval(() => {
      void this.syncOnce();
    }, intervalMs);
  }

  stop(): void {
    if (this.handle) {
      clearInterval(this.handle);
      this.handle = null;
    }
  }
}
