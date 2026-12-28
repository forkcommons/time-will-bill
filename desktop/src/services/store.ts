/**
 * Typed desktop application state store.
 */

import type { ConnectionState } from '../connection/connection_state';
import { CONNECTION_STATE } from '../connection/connection_state';
import type {
  ExpenseSummary,
  InvoiceSummary,
  ProjectSummary,
  TaskSummary,
  TimeEntrySummary,
  TimerRecord,
} from './api';

export interface DesktopSnapshot {
  appVersion: string;
  serverVersion: string | null;
  connectionState: ConnectionState;
  connectionError: string | null;
  serverUrl: string;
  apiToken: string | null;
  username: string | null;
  timerActive: boolean;
  timerPaused: boolean;
  timer: TimerRecord | null;
  idlePromptToken: string | null;
  idleUnansweredAction: 'review' | 'auto_stop';
  needsReview: boolean;
  projects: ProjectSummary[];
  tasks: TaskSummary[];
  entries: TimeEntrySummary[];
  expenses: ExpenseSummary[];
  invoices: InvoiceSummary[];
  locale: 'en' | 'de';
  theme: 'system' | 'light' | 'dark';
  lastSyncAt: string | null;
}

export function createInitialSnapshot(): DesktopSnapshot {
  return {
    appVersion: '0.1.1',
    serverVersion: null,
    connectionState: CONNECTION_STATE.NOT_CONFIGURED,
    connectionError: null,
    serverUrl: '',
    apiToken: null,
    username: null,
    timerActive: false,
    timerPaused: false,
    timer: null,
    idlePromptToken: null,
    idleUnansweredAction: 'review',
    needsReview: false,
    projects: [],
    tasks: [],
    entries: [],
    expenses: [],
    invoices: [],
    locale: 'en',
    theme: 'system',
    lastSyncAt: null,
  };
}

export class DesktopStore {
  private state: DesktopSnapshot = createInitialSnapshot();
  private readonly listeners = new Set<() => void>();

  getState(): DesktopSnapshot {
    return this.state;
  }

  update(patch: Partial<DesktopSnapshot>): void {
    this.state = { ...this.state, ...patch };
    for (const listener of this.listeners) listener();
  }

  subscribe(listener: () => void): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }
}
