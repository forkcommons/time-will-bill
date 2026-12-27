/**
 * Single-flight timer mutations with reconciliation after ambiguous failures.
 */

import type { DesktopApiClient, TimerRecord } from '../services/api';

export interface ReconcileResult {
  ok: boolean;
  reconciled: boolean;
  timer?: TimerRecord | null;
  message?: string;
}

let startFlight: Promise<ReconcileResult> | null = null;
let stopFlight: Promise<ReconcileResult> | null = null;

function isAmbiguous(error: unknown): boolean {
  if (!error || typeof error !== 'object') return true;
  const e = error as { status?: number; code?: string };
  return (
    e.status === undefined ||
    e.code === 'TIMEOUT' ||
    e.code === 'NETWORK' ||
    e.code === 'ECONNRESET' ||
    e.code === 'ETIMEDOUT'
  );
}

export async function startTimerWithReconcile(
  client: Pick<DesktopApiClient, 'startTimer' | 'getTimerStatus'>,
  payload: { projectId: number; taskId?: number | null; notes?: string },
): Promise<ReconcileResult> {
  if (startFlight) return startFlight;
  startFlight = (async () => {
    try {
      const res = await client.startTimer(payload);
      return { ok: true, reconciled: false, timer: (res.timer as TimerRecord | undefined) ?? null };
    } catch (error) {
      if (!isAmbiguous(error)) throw error;
      const status = await client.getTimerStatus().catch(() => null);
      if (status?.active && status.timer) {
        return {
          ok: true,
          reconciled: true,
          timer: status.timer,
          message: 'Timer already running on server.',
        };
      }
      throw error;
    }
  })();
  try {
    return await startFlight;
  } finally {
    startFlight = null;
  }
}

export async function stopTimerWithReconcile(
  client: Pick<DesktopApiClient, 'stopTimer' | 'getTimerStatus'>,
): Promise<ReconcileResult> {
  if (stopFlight) return stopFlight;
  stopFlight = (async () => {
    try {
      await client.stopTimer();
      return { ok: true, reconciled: false, timer: null };
    } catch (error) {
      const e = error as { status?: number; code?: string };
      if (e.status === 400 && e.code === 'no_active_timer') {
        return { ok: true, reconciled: true, timer: null, message: 'Timer already stopped.' };
      }
      if (!isAmbiguous(error)) throw error;
      const status = await client.getTimerStatus().catch(() => null);
      if (status && !status.active) {
        return { ok: true, reconciled: true, timer: null, message: 'Timer already stopped on server.' };
      }
      throw error;
    }
  })();
  try {
    return await stopFlight;
  } finally {
    stopFlight = null;
  }
}
