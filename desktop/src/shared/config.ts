import { listen } from '@tauri-apps/api/event';

/**
 * Shared desktop configuration bridge.
 * Uses Tauri v2 IPC (`window.__TAURI_INTERNALS__`) backed by OS keychain storage
 * and a native Rust HTTP proxy when running inside the desktop shell.
 */

export interface TauriInvoke {
  <T = unknown>(cmd: string, args?: Record<string, unknown>): Promise<T>;
}

interface TauriGlobal {
  __TAURI_INTERNALS__?: {
    invoke: TauriInvoke;
  };
}

export function getTauriInvoke(): TauriInvoke | null {
  if (typeof window === 'undefined') return null;
  const t = window as unknown as TauriGlobal;
  return typeof t.__TAURI_INTERNALS__?.invoke === 'function' ? t.__TAURI_INTERNALS__.invoke : null;
}

export async function listenTauriEvent<T>(event: string, handler: (payload: T) => void): Promise<() => void> {
  if (!getTauriInvoke()) return () => undefined;
  return listen<T>(event, (ev) => handler(ev.payload));
}

export async function nativeApiRequest(req: {
  method: string;
  url: string;
  token?: string | null;
  body?: string;
  timeoutMs?: number;
}): Promise<{ status: number; body: string } | null> {
  const invoke = getTauriInvoke();
  if (!invoke) return null;
  return invoke<{ status: number; body: string }>('api_request', {
    req: {
      method: req.method,
      url: req.url,
      token: req.token ?? null,
      body: req.body ?? null,
      timeout_ms: req.timeoutMs ?? 15_000,
    },
  });
}

export async function notifyNative(title: string, body: string): Promise<void> {
  const invoke = getTauriInvoke();
  if (invoke) {
    await invoke('notify_user', { title, body }).catch(() => undefined);
    return;
  }
  if (typeof Notification !== 'undefined' && Notification.permission === 'granted') {
    new Notification(title, { body });
  }
}

export async function clearNativeIdleGrace(): Promise<void> {
  const invoke = getTauriInvoke();
  if (invoke) {
    await invoke('idle_clear_grace').catch(() => undefined);
  }
}

export async function updateNativeShortcuts(config: {
  toggle_timer: string;
  show_window: string;
}): Promise<{ toggle_timer: string; show_window: string } | null> {
  const invoke = getTauriInvoke();
  if (!invoke) return null;
  return invoke<{ toggle_timer: string; show_window: string }>('shortcuts_update', { config });
}

export interface KeyValueStore {
  get(key: string): Promise<string | null>;
  set(key: string, value: string): Promise<void>;
  delete(key: string): Promise<void>;
  clear(): Promise<void>;
}

const memoryStore = new Map<string, string>();

export function createMemoryStore(): KeyValueStore {
  const data = new Map<string, string>();
  return {
    async get(key) {
      return data.has(key) ? (data.get(key) ?? null) : null;
    },
    async set(key, value) {
      data.set(key, value);
    },
    async delete(key) {
      data.delete(key);
    },
    async clear() {
      data.clear();
    },
  };
}

export async function storeGet(key: string): Promise<string | null> {
  const invoke = getTauriInvoke();
  if (invoke) {
    const val = await invoke<string | null>('store_get', { key });
    return val ?? null;
  }
  return memoryStore.get(key) ?? null;
}

export async function storeSet(key: string, value: string): Promise<void> {
  const invoke = getTauriInvoke();
  if (invoke) {
    await invoke('store_set', { key, value });
    return;
  }
  memoryStore.set(key, value);
}

export async function storeDelete(key: string): Promise<void> {
  const invoke = getTauriInvoke();
  if (invoke) {
    await invoke('store_delete', { key });
    return;
  }
  memoryStore.delete(key);
}

export async function storeClear(): Promise<void> {
  const invoke = getTauriInvoke();
  if (invoke) {
    await invoke('store_clear');
    return;
  }
  memoryStore.clear();
}

export async function getAppVersion(): Promise<string> {
  const invoke = getTauriInvoke();
  if (invoke) {
    return invoke<string>('app_version');
  }
  return '0.1.0';
}

export async function updateNativeTray(state: {
  running: boolean;
  paused: boolean;
  elapsedLabel: string;
}): Promise<void> {
  const invoke = getTauriInvoke();
  if (invoke) {
    await invoke('tray_update', {
      timerState: {
        running: state.running,
        paused: state.paused,
        elapsed_label: state.elapsedLabel,
      },
    });
  }
}

export interface IdleEvalEvent {
  kind: 'none' | 'show_prompt' | 'dismiss_prompt' | 'needs_review';
  idle_notified_at?: string;
  idle_timeout_minutes?: number;
  unanswered_action?: 'review' | 'auto_stop';
  grace_seconds?: number;
  timer_id?: number | null;
}

export async function evaluateNativeIdle(snapshot: {
  active: boolean;
  paused: boolean;
  timer_id: number | null;
  idle_timeout_minutes?: number;
  idle_unanswered_action?: string;
  idle_notified: boolean;
  idle_notified_at?: string | null;
  needs_review: boolean;
}): Promise<{ event: IdleEvalEvent; sendHeartbeat: boolean } | null> {
  const invoke = getTauriInvoke();
  if (!invoke) return null;
  const [event, sendHeartbeat] = await invoke<[IdleEvalEvent, boolean]>('idle_evaluate_status', {
    snapshot,
  });
  return { event, sendHeartbeat };
}
