// 3 言語のキーが完全一致すること、プレースホルダがそろっていることを固定する。
import { describe, expect, it, vi } from "vitest";

import { en } from "./en";
import { ja } from "./ja";
import { zh } from "./zh";
import { parseLanguage, resolveLanguage, SUPPORTED } from "./index";

function placeholders(text: string): string[] {
  return Array.from(text.matchAll(/\{\{(\w+)\}\}/g))
    .map((match) => match[1])
    .sort();
}

describe("i18n messages", () => {
  it("ja / en / zh have exactly the same keys", () => {
    const keys = Object.keys(ja).sort();
    expect(Object.keys(en).sort()).toEqual(keys);
    expect(Object.keys(zh).sort()).toEqual(keys);
  });

  it("no message is empty", () => {
    for (const [key, text] of Object.entries(ja)) {
      expect(text.trim(), key).not.toBe("");
      expect((en as Record<string, string>)[key].trim(), key).not.toBe("");
      expect((zh as Record<string, string>)[key].trim(), key).not.toBe("");
    }
  });

  it("placeholders match across languages", () => {
    for (const [key, text] of Object.entries(ja)) {
      const expected = placeholders(text);
      expect(placeholders((en as Record<string, string>)[key]), key).toEqual(expected);
      expect(placeholders((zh as Record<string, string>)[key]), key).toEqual(expected);
    }
  });

  it("has the three supported languages", () => {
    expect(SUPPORTED).toEqual(["ja", "en", "zh"]);
  });
});

describe("language resolution", () => {
  it("parses tags", () => {
    expect(parseLanguage("ja")).toBe("ja");
    expect(parseLanguage("ja-JP")).toBe("ja");
    expect(parseLanguage("en_US.UTF-8")).toBe("en");
    expect(parseLanguage("zh-CN")).toBe("zh");
    expect(parseLanguage("auto")).toBeNull();
    expect(parseLanguage("fr")).toBeNull();
  });

  it("falls back to ja when nothing matches", () => {
    expect(resolveLanguage("ja")).toBe("ja");
    expect(resolveLanguage("zh")).toBe("zh");
    expect(resolveLanguage("en")).toBe("en");
    // auto は OS の言語。テスト環境（node / jsdom）で navigator の有無も値も違うので、
    // 対応言語のどれかに解決することと、en-US なら en になることを固定する。
    expect(SUPPORTED).toContain(resolveLanguage("auto"));
    vi.stubGlobal("navigator", { language: "en-US", languages: ["en-US"] });
    try {
      expect(resolveLanguage("auto")).toBe("en");
    } finally {
      vi.unstubAllGlobals();
    }
  });
});
