import type { TimerRecord } from '../services/api';

export function elapsedSeconds(timer: Partial<TimerRecord> | null | undefined, nowMs: number = Date.now()): number {
  if (!timer?.start_time) return 0;
  const start = Date.parse(timer.start_time);
  if (Number.isNaN(start)) return 0;
  const end = timer.paused_at ? Date.parse(timer.paused_at) : nowMs;
  if (Number.isNaN(end)) return 0;
  return Math.max(0, Math.floor((end - start) / 1000) - Number(timer.break_seconds ?? 0));
}

export function formatElapsedClock(totalSeconds: number): string {
  const s = Math.max(0, Math.floor(totalSeconds));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const sec = s % 60;
  return `${String(h).padStart(2, '0')}:${String(m).padStart(2, '0')}:${String(sec).padStart(2, '0')}`;
}

export function formatMoney(amount: string | number | null | undefined, currency = 'USD'): string {
  const n = Number(amount ?? 0);
  if (!Number.isFinite(n)) return `${currency} 0.00`;
  return `${currency} ${n.toFixed(2)}`;
}
