// Light, dark or like the system; and the language. Kept in this browser and sent to the program.
import { createContext, useContext } from "react";

export type Theme = "light" | "dark" | "system";

export function applyTheme(theme: Theme) {
  const dark = theme === "dark" || (theme === "system" && matchMedia("(prefers-color-scheme: dark)").matches);
  document.documentElement.dataset.theme = dark ? "dark" : "light";
}

/** Puts the variables of `/api/v1/settings/look` on the page and removes the ones of before. */
export function applyLook(
  root: HTMLElement,
  vars: { name: string; value: string }[],
  previous: string[],
): string[] {
  for (const name of previous) root.style.removeProperty(name);
  for (const v of vars) root.style.setProperty(v.name, v.value);
  return vars.map((v) => v.name);
}

export const stored = (key: string) => {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
};
export const store = (key: string, value: string) => {
  try {
    localStorage.setItem(key, value);
  } catch {
    // No storage: the choice holds until the page is closed.
  }
};

export interface Prefs {
  theme: Theme;
  setTheme: (theme: Theme) => void;
  language: string;
  setLanguage: (code: string) => void;
}
export const PrefsContext = createContext<Prefs>({ theme: "system", setTheme: () => {}, language: "en", setLanguage: () => {} });
export const usePrefs = () => useContext(PrefsContext);

/** The server theme wins only when it changes from the one seen before. A new choice of this
 * browser stays also while its save is on the way or fails offline. */
export function newerServerTheme(
  seen: Theme | null,
  fromServer: Theme | undefined,
): { adopt: boolean; seen: Theme | null } {
  if (!fromServer) return { adopt: false, seen };
  if (seen === null) return { adopt: false, seen: fromServer };
  if (fromServer !== seen) return { adopt: true, seen: fromServer };
  return { adopt: false, seen };
}
