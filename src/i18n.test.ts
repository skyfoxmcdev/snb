import { describe, expect, it } from "vitest";
import {
  errorMessage,
  errorText,
  pickText,
  resolveLanguage,
  strings,
} from "./i18n";

const tFor = (lang: "fr" | "en") => (key: string) => strings[lang][key] || strings.en[key] || key;

describe("resolveLanguage", () => {
  it("uses an explicit player choice before the system language", () => {
    expect(resolveLanguage("fr", ["en-US"])).toBe("fr");
    expect(resolveLanguage("en", ["fr-FR"])).toBe("en");
  });

  it("uses the first supported system language when the setting is empty", () => {
    expect(resolveLanguage("", ["fr-CA", "en-US"])).toBe("fr");
    expect(resolveLanguage(undefined, ["en-GB", "fr-FR"])).toBe("en");
    expect(resolveLanguage(null, ["es-ES", "fr-FR"])).toBe("fr");
  });

  it("falls back to English when the system language is not supported", () => {
    expect(resolveLanguage("", ["de-DE"])).toBe("en");
    expect(resolveLanguage("", [])).toBe("en");
  });
});

describe("translations", () => {
  it("keeps the French and English key sets identical", () => {
    expect(Object.keys(strings.fr).sort()).toEqual(Object.keys(strings.en).sort());
  });

  it("translates known error codes and keeps parameter values", () => {
    expect(errorText(tFor("fr"), "memory_min_too_low", { minMb: "4096" })).toContain("4096");
    expect(errorText(tFor("en"), "memory_min_too_low", { minMb: "4096" })).toContain("4096");
    expect(errorMessage(tFor("fr"), { code: "game_running" })).toBe(
      "Minecraft est en cours d'exécution.",
    );
    expect(errorMessage(tFor("en"), { code: "game_running" })).toBe("Minecraft is running.");
    expect(errorText(tFor("en"), "unknown_code_xyz")).toBe("unknown_code_xyz");
  });

  it("picks localized remote text with a fallback", () => {
    expect(pickText({ fr: "Bonjour", en: "Hello" }, "fr")).toBe("Bonjour");
    expect(pickText({ fr: "Bonjour" }, "en")).toBe("Bonjour");
  });
});
