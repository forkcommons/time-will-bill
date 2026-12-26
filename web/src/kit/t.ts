// Every visible text goes through t(). The English text is the key.
type Entry = string | Partial<Record<Intl.LDMLPluralRule, string>>;
export type Dictionary = Record<string, Entry>;
export type Vars = Record<string, string | number>;

export const LANGUAGES: Record<string, string> = {
  en: "English", nl: "Nederlands", de: "Deutsch", fr: "Français", it: "Italiano", fi: "Suomi",
  es: "Español", pt: "Português", no: "Norsk", ar: "العربية", he: "עברית",
};
const RTL = new Set(["ar", "he"]);
const files = import.meta.glob<{ default: Dictionary }>("../lang/*.json");

let dictionary: Dictionary = {};
let current = "en";
/** Marks every translated text, so that the walk can find texts that did not come from t(). */
let pseudo = false;

export const language = () => current;
export const isRtl = (code: string) => RTL.has(code);
export const setPseudo = (on: boolean) => {
  pseudo = on;
};

export async function loadLanguage(code: string): Promise<void> {
  const next = code in LANGUAGES ? code : "en";
  const load = files[`../lang/${next}.json`];
  dictionary = load ? (await load()).default : {};
  current = next;
  if (typeof document !== "undefined") {
    document.documentElement.lang = next;
    document.documentElement.dir = RTL.has(next) ? "rtl" : "ltr";
  }
}

function fill(text: string, vars?: Vars): string {
  const out = vars ? text.replace(/\{(\w+)\}/g, (all, name: string) => (name in vars ? String(vars[name]) : all)) : text;
  return pseudo ? `⟦${out}⟧` : out;
}

export function t(key: string, vars?: Vars): string {
  const entry = dictionary[key];
  return fill(typeof entry === "string" && entry ? entry : key, vars);
}

/** Plural: tn("{count} hour", "{count} hours", n). The key in the language file is the singular. */
export function tn(one: string, other: string, count: number, vars?: Vars): string {
  const entry = dictionary[one];
  let text = count === 1 ? one : other;
  if (entry && typeof entry === "object") {
    text = entry[new Intl.PluralRules(current).select(count)] || entry.other || text;
  }
  return fill(text, { count, ...vars });
}

/** Marks a text for the text list; translate it with t() where it is shown. */
export const msg = (text: string): string => text;
