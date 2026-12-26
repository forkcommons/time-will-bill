// Keyboard shortcut helpers, the same rules as the old program and the Rust frame crate.

export interface ShortcutRow {
  id: string;
  name: string;
  description: string;
  category: string;
  context: string;
  default_key: string;
  current_key: string;
}

export interface ShortcutConfig {
  shortcuts: ShortcutRow[];
  overrides: Record<string, string>;
}

/** lower case, one space between words, Ctrl on every system. */
export function normalizeKey(key: string): string {
  return key.trim().toLowerCase().replace(/\s+/g, " ").replace(/command|cmd/gi, "ctrl");
}

/** The key combination of a keydown event, as stored for a person. */
export function eventToKey(e: KeyboardEvent): string {
  const parts: string[] = [];
  if (e.ctrlKey || e.metaKey) parts.push("Ctrl");
  if (e.altKey) parts.push("Alt");
  if (e.shiftKey) parts.push("Shift");
  let key = e.key;
  if (key === " ") key = "Space";
  if (key.length === 1 && /[a-zA-Z0-9]/.test(key)) key = key.toUpperCase();
  return normalizeKey([...parts, key].join("+"));
}

/** The key that this person uses for a shortcut, or the default. */
export function ownKey(overrides: Record<string, string>, id: string, fallback: string): string {
  return normalizeKey(overrides[id] ?? "") || fallback;
}

/** A key for people to read: Ctrl, Shift, Alt with their symbols. */
export function formatKeyDisplay(key: string): string {
  if (!key) return "";
  const mac = typeof navigator !== "undefined" && /mac|iphone|ipad/i.test(navigator.platform ?? "");
  return key
    .split("+")
    .map((part) => {
      const k = part.trim();
      if (k === "ctrl") return mac ? "⌘" : "Ctrl";
      if (k === "shift") return "⇧";
      if (k === "alt") return "⌥";
      if (k === "enter") return "↵";
      if (k === " ") return "␣";
      return k.length === 1 ? k.toUpperCase() : k;
    })
    .join(" + ");
}

/** True when the key went into a field, an editor or an open dialog. */
export function isTyping(target: EventTarget | null): boolean {
  const el = target as HTMLElement | null;
  return Boolean(el?.closest?.("input, textarea, select, [contenteditable], dialog"));
}
