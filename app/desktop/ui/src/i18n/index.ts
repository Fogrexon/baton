// i18next の初期化と、設定値（auto / ja / en / zh）からの言語解決。
import i18n from "i18next";
import { initReactI18next } from "react-i18next";

import { en } from "./en";
import { ja } from "./ja";
import { zh } from "./zh";

export type LangCode = "ja" | "en" | "zh";

export const LANGUAGE_SETTINGS = ["auto", "ja", "en", "zh"] as const;
export type LanguageSetting = (typeof LANGUAGE_SETTINGS)[number];

export const SUPPORTED: LangCode[] = ["ja", "en", "zh"];

/** "ja-JP" / "en_US.UTF-8" などから言語を拾う。auto や不明は null。 */
export function parseLanguage(value: string | null | undefined): LangCode | null {
  const text = (value ?? "").trim().toLowerCase();
  if (text === "" || text === "auto") return null;
  if (text.startsWith("ja")) return "ja";
  if (text.startsWith("zh")) return "zh";
  if (text.startsWith("en")) return "en";
  return null;
}

function fromNavigator(): LangCode {
  if (typeof navigator === "undefined") return "ja";
  const candidates = [navigator.language, ...(navigator.languages ?? [])];
  for (const candidate of candidates) {
    const parsed = parseLanguage(candidate);
    if (parsed !== null) return parsed;
  }
  return "ja";
}

/** 設定値から、実際に使う言語を決める。判定できないときは ja。 */
export function resolveLanguage(setting: string | null | undefined): LangCode {
  return parseLanguage(setting) ?? fromNavigator();
}

export function setupI18n(): typeof i18n {
  if (i18n.isInitialized) return i18n;
  void i18n.use(initReactI18next).init({
    resources: {
      ja: { translation: ja },
      en: { translation: en },
      zh: { translation: zh },
    },
    lng: "ja",
    fallbackLng: "ja",
    supportedLngs: SUPPORTED,
    interpolation: { escapeValue: false },
    returnNull: false,
  });
  return i18n;
}

/** 言語を切り替える。解決した言語を返す。 */
export function applyLanguage(setting: string | null | undefined): LangCode {
  const lang = resolveLanguage(setting);
  if (i18n.language !== lang) {
    void i18n.changeLanguage(lang);
  }
  return lang;
}

export { i18n };
export default i18n;
