// Light, dark or like the system; and the language. Kept in this browser and sent to the program.
import { createContext, useContext } from "react";

export type Theme = "light" | "dark" | "system";

export function applyTheme(theme: Theme) {
  const dark = theme === "dark" || (theme === "system" && matchMedia("(prefers-color-scheme: dark)").matches);
  document.documentElement.dataset.theme = dark ? "dark" : "light";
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
