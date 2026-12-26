// Default shortcut keys for the pretend program (the real list comes from the Rust crate).
import { type ShortcutRow, normalizeKey } from "../../kit/keys.ts";

export type { ShortcutRow, ShortcutConfig } from "../../kit/keys.ts";
export { normalizeKey, eventToKey, formatKeyDisplay } from "../../kit/keys.ts";

export const DEFAULT_SHORTCUTS: Omit<ShortcutRow, "current_key">[] = [
  { id: "global_command_palette", name: "Open command palette", description: "Open command palette", category: "Global", context: "global", default_key: "ctrl+k" },
  { id: "global_search", name: "Toggle search", description: "Focus search box", category: "Global", context: "global", default_key: "ctrl+/" },
  { id: "global_sidebar", name: "Toggle sidebar", description: "Show/hide the sidebar", category: "Global", context: "global", default_key: "ctrl+b" },
  { id: "appearance_dark_mode", name: "Toggle dark mode", description: "Switch between light and dark themes", category: "Appearance", context: "global", default_key: "ctrl+d" },
  { id: "help_shortcuts_panel", name: "Show keyboard shortcuts", description: "Show keyboard shortcuts cheat sheet", category: "Help", context: "global", default_key: "shift+/" },
  { id: "actions_quick_actions", name: "Show quick actions", description: "Show quick actions menu", category: "Actions", context: "global", default_key: "shift+?" },
  { id: "nav_dashboard", name: "Go to Dashboard", description: "Navigate to the main dashboard", category: "Navigation", context: "global", default_key: "g d" },
  { id: "nav_projects", name: "Go to Projects", description: "View all projects", category: "Navigation", context: "global", default_key: "g p" },
  { id: "nav_tasks", name: "Go to Tasks", description: "View all tasks", category: "Navigation", context: "global", default_key: "g t" },
  { id: "nav_reports", name: "Go to Reports", description: "View reports", category: "Navigation", context: "global", default_key: "g r" },
  { id: "nav_invoices", name: "Go to Invoices", description: "View all invoices", category: "Navigation", context: "global", default_key: "g i" },
  { id: "create_project", name: "Create new project", description: "Create a new project", category: "Actions", context: "global", default_key: "c p" },
  { id: "create_task", name: "Create new task", description: "Create a new task", category: "Actions", context: "global", default_key: "c t" },
  { id: "create_client", name: "Create new client", description: "Create a new client", category: "Actions", context: "global", default_key: "c c" },
  { id: "timer_start", name: "Start timer", description: "Start a new timer", category: "Timer", context: "global", default_key: "t s" },
  { id: "timer_pause", name: "Pause timer", description: "Pause or stop the active timer", category: "Timer", context: "global", default_key: "t p" },
  { id: "timer_log", name: "Log time manually", description: "Log time manually", category: "Timer", context: "global", default_key: "t l" },
  { id: "table_select_all", name: "Select all rows", description: "Select all rows in the table", category: "Table", context: "table", default_key: "ctrl+a" },
  { id: "table_delete", name: "Delete selected", description: "Delete selected rows", category: "Table", context: "table", default_key: "delete" },
  { id: "table_clear_selection", name: "Clear selection", description: "Clear table selection", category: "Table", context: "table", default_key: "escape" },
  { id: "modal_close", name: "Close modal", description: "Close the active modal", category: "Modal", context: "modal", default_key: "escape" },
  { id: "modal_submit", name: "Submit form", description: "Submit form in modal", category: "Modal", context: "modal", default_key: "enter" },
  { id: "editing_save", name: "Save changes", description: "Save the current form", category: "Editing", context: "editing", default_key: "ctrl+s" },
  { id: "editing_undo", name: "Undo", description: "Undo last action", category: "Editing", context: "global", default_key: "ctrl+z" },
  { id: "editing_redo", name: "Redo", description: "Redo last action", category: "Editing", context: "global", default_key: "ctrl+shift+z" },
];

/** Defaults with the overrides of a person, as the server gives them. */
export function mergedShortcuts(overrides: Record<string, string> = {}): ShortcutRow[] {
  return DEFAULT_SHORTCUTS.map((s) => ({
    ...s,
    current_key: normalizeKey(overrides[s.id] ?? "") || s.default_key,
  }));
}
