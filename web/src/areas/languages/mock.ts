// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, problem, type MockRoute } from "../../../mock/handle.ts";
import type { DebugI18nReply, LanguageInfo } from "./types/index.ts";

const NAMES: [string, string][] = [
  ["en", "English"], ["nl", "Nederlands"], ["de", "Deutsch"], ["fr", "Français"],
  ["it", "Italiano"], ["fi", "Suomi"], ["es", "Español"], ["pt", "Português"],
  ["no", "Norsk"], ["ar", "العربية"], ["he", "עברית"],
];
const RTL = new Set(["ar", "he"]);
const FILES = ["ar", "de", "en", "es", "fi", "fr", "he", "it", "nl", "no", "pt"];

export function mock(): MockRoute[] {
  let defaultLocale = "en";
  let current = "en";
  const infos = (): LanguageInfo[] =>
    NAMES.map(([code, name]) => ({ code, name, rtl: RTL.has(code), default: code === defaultLocale }));
  return [
    ["GET", "/api/v1/languages", () =>
      ok({ default_locale: defaultLocale, current_locale: current, languages: infos() })],
    ["POST", "/api/v1/language", ({ body }) => {
      const language = String((body as { language?: string }).language ?? "").toLowerCase();
      if (!NAMES.some(([code]) => code === language)) return problem(400, "Invalid language", { code: "invalid", fields: { language: "Invalid language" } });
      current = language;
      return ok({ success: true, language, message: "Language updated successfully" });
    }],
    ["GET", "/api/v1/settings/languages", () => ok({ default_locale: defaultLocale })],
    ["PUT", "/api/v1/settings/languages", ({ body }) => {
      const next = String((body as { default_locale?: string }).default_locale ?? "");
      if (!NAMES.some(([code]) => code === next)) return problem(400, "Choose one of the list.", { fields: { default_locale: "Choose one of the list." } });
      defaultLocale = next;
      return ok({ default_locale: defaultLocale });
    }],
    ["GET", "/api/v1/debug/i18n", (): { status: number; body: DebugI18nReply } => ({
      status: 200,
      body: {
        current_locale: current,
        default_locale: defaultLocale,
        session_language: null,
        user_language: current === "en" ? null : current,
        rtl: RTL.has(current),
        languages: infos(),
        translation_files: FILES,
        nb_uses_no: true,
      },
    })],
  ];
}
