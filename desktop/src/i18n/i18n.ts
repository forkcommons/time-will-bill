import { de } from './de';
import { en, type TranslationKey } from './en';

export type Locale = 'en' | 'de';

const DICTIONARIES: Record<Locale, Record<TranslationKey, string>> = {
  en,
  de,
};

export function t(locale: Locale, key: TranslationKey): string {
  return DICTIONARIES[locale]?.[key] ?? en[key];
}
