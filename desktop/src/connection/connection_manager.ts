/**
 * Connection lifecycle, server URL validation, and TLS/network error classification.
 */

import { CONNECTION_STATE, type ConnectionState } from './connection_state';
import { normalizeServerUrl } from '../services/api';

export interface ValidatedUrl {
  ok: boolean;
  url?: string;
  message?: string;
}

export function validateServerUrl(raw: string): ValidatedUrl {
  const normalized = normalizeServerUrl(raw);
  if (!normalized) {
    return { ok: false, message: 'Enter your Time Will Bill server URL.' };
  }
  try {
    const parsed = new URL(normalized);
    if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
      return { ok: false, message: 'Server URL must start with http:// or https://.' };
    }
    return { ok: true, url: normalized };
  } catch {
    return { ok: false, message: 'Server URL is not a valid address.' };
  }
}

export function classifyConnectionError(error: unknown): { state: ConnectionState; message: string } {
  const message = error instanceof Error ? error.message : String(error ?? 'Connection error');
  const lower = message.toLowerCase();
  if (lower.includes('certificate') || lower.includes('tls') || lower.includes('ssl')) {
    return { state: CONNECTION_STATE.ERROR, message: 'TLS certificate check failed. Verify server HTTPS setup.' };
  }
  if (lower.includes('timeout') || lower.includes('not reachable') || lower.includes('network') || lower.includes('fetch')) {
    return { state: CONNECTION_STATE.OFFLINE, message: 'Server is unreachable. Check your URL or network.' };
  }
  return { state: CONNECTION_STATE.ERROR, message };
}

export class ConnectionManager {
  private state: ConnectionState = CONNECTION_STATE.NOT_CONFIGURED;
  private lastError: string | null = null;
  private readonly listeners = new Set<(state: ConnectionState, error: string | null) => void>();

  getState(): ConnectionState {
    return this.state;
  }

  getLastError(): string | null {
    return this.lastError;
  }

  subscribe(listener: (state: ConnectionState, error: string | null) => void): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  transition(next: ConnectionState, error: string | null = null): void {
    this.state = next;
    this.lastError = error;
    for (const listener of this.listeners) {
      listener(this.state, this.lastError);
    }
  }
}
