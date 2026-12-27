/**
 * In-memory diagnostic event ring buffer (never leaves the device).
 */

export interface DiagnosticEntry {
  at: string;
  level: 'info' | 'warn' | 'error';
  area: string;
  message: string;
}

const MAX_ENTRIES = 100;
const entries: DiagnosticEntry[] = [];

export function recordDiagnostic(level: DiagnosticEntry['level'], area: string, message: string): void {
  entries.push({ at: new Date().toISOString(), level, area, message });
  if (entries.length > MAX_ENTRIES) {
    entries.splice(0, entries.length - MAX_ENTRIES);
  }
}

export function getDiagnostics(): readonly DiagnosticEntry[] {
  return [...entries];
}

export function clearDiagnostics(): void {
  entries.length = 0;
}
