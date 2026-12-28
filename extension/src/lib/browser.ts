/**
 * Typed WebExtension API shim for Chromium (`chrome`) and Firefox (`browser`).
 */

export interface StorageAreaLike {
  get(keys?: string | string[] | Record<string, unknown> | null): Promise<Record<string, unknown>>;
  set(items: Record<string, unknown>): Promise<void>;
  remove(keys: string | string[]): Promise<void>;
}

export interface StorageChange {
  oldValue?: unknown;
  newValue?: unknown;
}

export interface AlarmInfo {
  periodInMinutes?: number;
  delayInMinutes?: number;
}

export interface Alarm {
  name: string;
}

export interface NotificationButton {
  title: string;
}

export interface NotificationOptions {
  type: 'basic';
  iconUrl: string;
  title: string;
  message: string;
  priority?: number;
  requireInteraction?: boolean;
  buttons?: NotificationButton[];
}

export interface TabInfo {
  id?: number;
  url?: string;
}

export interface PortLike {
  name: string;
  onDisconnect: {
    addListener(callback: () => void): void;
  };
}

export interface PermissionsRequest {
  permissions?: string[];
  origins?: string[];
}

export type IdleState = 'active' | 'idle' | 'locked';

export interface ExtensionApi {
  storage: {
    local: StorageAreaLike;
    onChanged: {
      addListener(callback: (changes: Record<string, StorageChange>, area: string) => void): void;
    };
  };
  alarms: {
    get(name: string): Promise<Alarm | undefined>;
    create(name: string, info: AlarmInfo): void;
    clear(name: string): Promise<boolean>;
    onAlarm: {
      addListener(callback: (alarm: Alarm) => void): void;
    };
  };
  idle: {
    setDetectionInterval(seconds: number): void;
    queryState(detectionIntervalInSeconds: number, callback?: (state: IdleState) => void): Promise<IdleState> | void;
    onStateChanged: {
      addListener(callback: (newState: IdleState) => void): void;
    };
  };
  notifications: {
    create(id: string, options: NotificationOptions): Promise<string | undefined> | void;
    clear(id: string): Promise<boolean | undefined> | void;
    onButtonClicked: {
      addListener(callback: (notificationId: string, buttonIndex: number) => void): void;
    };
    onClicked: {
      addListener(callback: (notificationId: string) => void): void;
    };
  };
  action: {
    setBadgeText(details: { text: string }): void;
    setBadgeBackgroundColor(details: { color: string }): void;
    setIcon(details: { path: Record<number, string> }): void;
    setTitle(details: { title: string }): void;
  };
  runtime: {
    onInstalled: { addListener(callback: () => void): void };
    onStartup: { addListener(callback: () => void): void };
    onMessage: {
      addListener(
        callback: (
          message: unknown,
          sender: unknown,
          sendResponse: (response: unknown) => void,
        ) => boolean | void,
      ): void;
    };
    onConnect: { addListener(callback: (port: PortLike) => void): void };
    sendMessage(message: unknown): Promise<unknown>;
    connect(connectInfo: { name: string }): PortLike;
    openOptionsPage(): void | Promise<void>;
    getManifest?: () => { version?: string };
  };
  tabs: {
    create(details: { url: string }): Promise<TabInfo> | void;
    query(queryInfo: { active: boolean; currentWindow: boolean }): Promise<TabInfo[]>;
  };
  permissions: {
    contains(permissions: PermissionsRequest): Promise<boolean>;
    request(permissions: PermissionsRequest): Promise<boolean>;
  };
}

interface ExtensionGlobal {
  browser?: ExtensionApi;
  chrome?: ExtensionApi;
}

export function getExtensionApi(target: ExtensionGlobal = globalThis as unknown as ExtensionGlobal): ExtensionApi {
  if (target.browser) return target.browser;
  if (target.chrome) return target.chrome;
  throw new Error('WebExtension API (browser/chrome) is unavailable in this environment.');
}

export function tryGetExtensionApi(
  target: ExtensionGlobal = globalThis as unknown as ExtensionGlobal,
): ExtensionApi | null {
  return target.browser ?? target.chrome ?? null;
}

export async function ensureHostPermission(api: ExtensionApi, originPattern: string): Promise<{ ok: boolean; message?: string }> {
  const already = await api.permissions.contains({ origins: [originPattern] });
  if (already) return { ok: true };
  const granted = await api.permissions.request({ origins: [originPattern] });
  if (!granted) {
    return {
      ok: false,
      message: 'Permission to contact this server was denied. Allow access when prompted.',
    };
  }
  return { ok: true };
}

/**
 * Query OS idle state safely on both Firefox MV3 (Promise-based 1-arg)
 * and Chromium MV3 (callback or Promise).
 */
export async function queryIdleState(api: ExtensionApi, seconds: number): Promise<IdleState> {
  return new Promise<IdleState>((resolve) => {
    let settled = false;
    const finish = (state: IdleState): void => {
      if (!settled) {
        settled = true;
        resolve(state);
      }
    };
    try {
      const fn = api.idle.queryState as unknown as (s: number, cb?: (st: IdleState) => void) => unknown;
      const maybePromise = fn.length >= 2 ? fn(seconds, finish) : fn(seconds);
      if (maybePromise && typeof (maybePromise as PromiseLike<IdleState>).then === 'function') {
        (maybePromise as PromiseLike<IdleState>).then(
          (st) => finish(st),
          () => finish('idle'),
        );
      }
    } catch {
      finish('idle');
    }
  });
}
