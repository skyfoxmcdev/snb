import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { DhProgress } from "./types";
import { BrandMark } from "./ui/Logo";
import { brandingDefaults } from "./branding";
import { IconClose } from "./ui/Icons";
import {
  errorMessage,
  errorText,
  fillTemplate,
  resolveLanguage,
  strings,
} from "./i18n";
import "./styles.css";

interface Settings {
  schemaVersion: number;
  username: string; gameDir: string; javaPath: string; language: string; theme: string;
  minMemoryMb: number; maxMemoryMb: number; width: number; height: number; fullscreen: boolean;
  jvmArgs: string; gameArgs: string; autoInstallJava: boolean; autoBackup: boolean;
  backupIntervalHours: number; backupRetention: number; lastBackupMs: number; onboardingComplete: boolean;
}
interface Bootstrap {
  settings: Settings;
  totalMemoryMb: number;
  launcherVersion: string;
  runtime: { javaMajor: number; minecraft: { version: string }; neoforge: { version: string } };
  remote?: { appearance?: { logoUrl?: string | null } };
}
interface InstallReport {
  ready: boolean;
  error?: { code: string; detail?: string; params?: Record<string, string> };
  currentStep?: string;
  steps: { id: string; status: string }[];
  running: boolean;
}

type Section = "profile" | "launcher" | "java" | "performance" | "display" | "backups" | "folders" | "about";

// The shipped allocation range, mirroring MIN_MEMORY_MB / MAX_MEMORY_MB in
// crates/snb-core/src/settings.rs. Anything outside it is clamped, never stored.
const MIN_MEMORY_MB = 4096;
const MAX_MEMORY_MB = 8192;

function MemoryField({
  value,
  min,
  max,
  onChange,
}: {
  value: number;
  min: number;
  max: number;
  onChange: (value: number) => void;
}) {
  const [text, setText] = useState(String(value));

  useEffect(() => {
    setText(String(value));
  }, [value]);

  return (
    <input
      type="number"
      inputMode="numeric"
      min={min}
      max={max}
      step={512}
      value={text}
      onChange={(event) => {
        const raw = event.target.value;
        setText(raw);
        const parsed = Number.parseInt(raw, 10);
        // Intermediate keystrokes ("4", "40") stay in the box; only a value
        // already inside the range reaches the draft.
        if (Number.isFinite(parsed) && parsed >= min && parsed <= max) onChange(parsed);
      }}
      onBlur={() => {
        const parsed = Number.parseInt(text, 10);
        const clamped = Number.isFinite(parsed) ? Math.min(max, Math.max(min, parsed)) : value;
        setText(String(clamped));
        if (clamped !== value) onChange(clamped);
      }}
    />
  );
}

function Toggle({ checked, onChange, label }: { checked: boolean; onChange: (value: boolean) => void; label: string }) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      className="switch"
      onClick={() => onChange(!checked)}
    />
  );
}

export default function SettingsApp() {
  const [boot, setBoot] = useState<Bootstrap | null>(null);
  const [draft, setDraft] = useState<Settings | null>(null);
  const [status, setStatus] = useState("");
  const [error, setError] = useState("");
  const [repair, setRepair] = useState<InstallReport | null>(null);
  const [dhBusy, setDhBusy] = useState(false);
  const [dhStatus, setDhStatus] = useState("");
  const [dhProgress, setDhProgress] = useState<DhProgress | null>(null);
  const [section, setSection] = useState<Section>("profile");
  const unsaved = useRef(false);

  const lang = resolveLanguage(draft?.language ?? boot?.settings.language);
  const t = (key: string) => strings[lang][key] || strings.en[key] || key;

  // The backend clamps to min(shipped maximum, real RAM); the fields must show
  // and enforce the same bounds, otherwise a small machine saves a value the
  // window never displays.
  const memoryCeiling = boot?.totalMemoryMb && boot.totalMemoryMb > 0
    ? Math.min(MAX_MEMORY_MB, boot.totalMemoryMb)
    : MAX_MEMORY_MB;
  const memoryFloor = Math.min(MIN_MEMORY_MB, memoryCeiling);

  const load = async () => {
    try {
      const payload = await invoke<Bootstrap>("bootstrap");
      setBoot(payload);
      setDraft(payload.settings);
      setError("");
      unsaved.current = false;
    } catch (cause) {
      setError(errorMessage(t, cause));
    }
  };

  useEffect(() => {
    void load();
    const unInstall = listen<InstallReport>("install-progress", (event) => setRepair(event.payload));
    const unDhProgress = listen<DhProgress>("dh-progress", (event) => {
      const payload = event.payload;
      if (payload.stage === "download" || payload.stage === "install") setDhProgress(payload);
      else setDhProgress(null);
    });
    // This window stays mounted while hidden; reload whenever it is reopened.
    const unRefresh = listen("settings-refresh", () => {
      void load();
    });
    let unFocus: (() => void) | undefined;
    void getCurrentWindow()
      .onFocusChanged(({ payload: focused }) => {
        if (focused && !unsaved.current) void load();
      })
      .then((fn) => {
        unFocus = fn;
      });
    return () => {
      void unInstall.then((fn) => fn());
      void unDhProgress.then((fn) => fn());
      void unRefresh.then((fn) => fn());
      unFocus?.();
    };
  }, []);

  useEffect(() => {
    document.documentElement.lang = lang;
    document.title = t("settingsWindowTitle");
    if (!draft) return;
    const theme =
      draft.theme === "system"
        ? window.matchMedia?.("(prefers-color-scheme: light)").matches
          ? "light"
          : "dark"
        : draft.theme;
    document.documentElement.dataset.theme = theme;
  }, [draft?.theme, draft?.language, boot?.settings.language, lang]);

  const patch = (values: Partial<Settings>) => {
    unsaved.current = true;
    setDraft((current) => (current ? { ...current, ...values } : current));
  };

  const save = async () => {
    if (!draft) return;
    setError("");
    try {
      if (boot && draft.username !== boot.settings.username && !confirm(t("usernameConfirm"))) return;
      const saved = await invoke<Settings>("save_settings", { settings: draft });
      setDraft(saved);
      unsaved.current = false;
      setBoot((current) => (current ? { ...current, settings: saved } : current));
      const nextLang = resolveLanguage(saved.language);
      setStatus(strings[nextLang].saved || strings.en.saved);
      window.setTimeout(() => setStatus(""), 2500);
    } catch (cause) {
      setError(errorMessage(t, cause));
    }
  };

  const runRepair = async () => {
    setError("");
    setRepair(null);
    try {
      const report = await invoke<InstallReport>("install_game", { repair: true });
      setRepair(report);
      if (report.error) {
        setError(errorText(t, report.error.code, report.error.params, report.error.detail));
      }
    } catch (cause) {
      setError(errorMessage(t, cause));
    }
  };

  const forceDistantHorizons = async () => {
    setError("");
    setDhStatus(t("dhBusy"));
    setDhProgress(null);
    setDhBusy(true);
    try {
      const result = await invoke<{ status: string; folder: string; files: number; bytes: number }>(
        "force_sync_distant_horizons",
      );
      setDhProgress(null);
      setDhStatus(`${t("dhDone")} (${result.folder})`);
    } catch (cause) {
      setDhProgress(null);
      setDhStatus(errorMessage(t, cause));
    } finally {
      setDhBusy(false);
    }
  };

  const sections: { id: Section; label: string }[] = [
    { id: "profile", label: t("navProfile") },
    { id: "launcher", label: t("navLauncher") },
    { id: "java", label: t("navJava") },
    { id: "performance", label: t("navPerformance") },
    { id: "display", label: t("navDisplay") },
    { id: "backups", label: t("navBackups") },
    { id: "folders", label: t("navFolders") },
    { id: "about", label: t("navAbout") },
  ];

  if (!draft) {
    return (
      <main className="settings-root">
        <div className="settings-topbar" data-tauri-drag-region>
          <div className="settings-identity" data-tauri-drag-region>
            <BrandMark logoUrl={boot?.remote?.appearance?.logoUrl || brandingDefaults.logoUrl} size={26} />
            <h1 data-tauri-drag-region>{t("title")}</h1>
          </div>
          <button type="button" className="ghost-button" onClick={() => void getCurrentWindow().close()} aria-label={t("close")}>
            <IconClose size={16} />
          </button>
        </div>
        <p className="settings-note" style={{ padding: 24 }}>{error || t("loading")}</p>
      </main>
    );
  }

  const currentStep = repair?.steps.find((step) => step.id === repair.currentStep);
  const javaMajor = boot?.runtime.javaMajor ?? 21;
  const dhPercent =
    dhProgress && dhProgress.total > 0
      ? Math.min(100, Math.round((dhProgress.current / dhProgress.total) * 100))
      : 0;

  return (
    <main className="settings-root">
      <div className="settings-topbar" data-tauri-drag-region>
        <div className="settings-identity" data-tauri-drag-region>
          <BrandMark logoUrl={boot?.remote?.appearance?.logoUrl || brandingDefaults.logoUrl} size={26} />
          <h1 data-tauri-drag-region>{t("title")}</h1>
        </div>
        <button type="button" className="ghost-button" onClick={() => void getCurrentWindow().close()} aria-label={t("close")}>
          <IconClose size={16} />
        </button>
      </div>

      <div className="settings-body">
        <nav className="settings-nav" aria-label={t("title")}>
          {sections.map((item) => (
            <button
              type="button"
              key={item.id}
              aria-current={section === item.id}
              onClick={() => setSection(item.id)}
            >
              {item.label}
            </button>
          ))}
        </nav>

        <div className="settings-content">
          {section === "profile" && (
            <section className="settings-section">
              <h2>{t("navProfile")}</h2>
              <p className="settings-lede">{t("profileLede")}</p>

              <div className="settings-row">
                <div className="settings-row-label">
                  <strong>{t("username")}</strong>
                  <span>{t("offlineProfile")}</span>
                </div>
                <div className="settings-control">
                  <input
                    value={draft.username}
                    maxLength={16}
                    spellCheck={false}
                    onChange={(event) => patch({ username: event.target.value })}
                  />
                </div>
              </div>
            </section>
          )}

          {section === "launcher" && (
            <section className="settings-section">
              <h2>{t("navLauncher")}</h2>
              <p className="settings-lede">{t("ledeLauncher")}</p>

              <div className="settings-row">
                <div className="settings-row-label">
                  <strong>{t("language")}</strong>
                  <span>{t("languageHint")}</span>
                </div>
                <div className="settings-control">
                  <select
                    value={draft.language || ""}
                    onChange={(event) => patch({ language: event.target.value })}
                  >
                    <option value="">{t("systemLanguage")}</option>
                    <option value="fr">{t("french")}</option>
                    <option value="en">{t("english")}</option>
                  </select>
                </div>
              </div>

              <div className="settings-row">
                <div className="settings-row-label"><strong>{t("theme")}</strong></div>
                <div className="settings-control">
                  <select value={draft.theme} onChange={(event) => patch({ theme: event.target.value })}>
                    <option value="system">{t("system")}</option>
                    <option value="dark">{t("dark")}</option>
                    <option value="light">{t("light")}</option>
                  </select>
                </div>
              </div>

              <div className="settings-row">
                <div className="settings-row-label"><strong>{t("gameDir")}</strong></div>
                <div className="settings-control">
                  <input value={draft.gameDir} spellCheck={false} onChange={(event) => patch({ gameDir: event.target.value })} />
                  <button
                    type="button"
                    className="text-link"
                    onClick={async () => {
                      const path = await invoke<string | null>("pick_directory", { language: lang });
                      if (path) patch({ gameDir: path });
                    }}
                  >
                    {t("choose")}
                  </button>
                </div>
              </div>
            </section>
          )}

          {section === "java" && (
            <section className="settings-section">
              <h2>{t("navJava")}</h2>
              <p className="settings-lede">{t("ledeJava")}</p>

              <div className="settings-row">
                <div className="settings-row-label">
                  <strong>{t("javaPath")}</strong>
                  <span>Java {javaMajor}</span>
                </div>
                <div className="settings-control">
                  <input
                    value={draft.javaPath}
                    spellCheck={false}
                    placeholder={fillTemplate(t("javaAutoPlaceholder"), { version: String(javaMajor) })}
                    onChange={(event) => patch({ javaPath: event.target.value })}
                  />
                  <button
                    type="button"
                    className="text-link"
                    onClick={async () => {
                      const path = await invoke<string | null>("pick_java_path", { language: lang });
                      if (path) patch({ javaPath: path });
                    }}
                  >
                    {t("choose")}
                  </button>
                </div>
              </div>

              <div className="settings-row">
                <div className="settings-row-label"><strong>{t("autoJava")}</strong></div>
                <div className="settings-control">
                  <Toggle
                    checked={draft.autoInstallJava}
                    label={t("autoJava")}
                    onChange={(value) => patch({ autoInstallJava: value })}
                  />
                </div>
              </div>
            </section>
          )}

          {section === "performance" && (
            <section className="settings-section">
              <h2>{t("navPerformance")}</h2>
              <p className="settings-lede">{t("ledePerformance")}</p>

              <div className="settings-row">
                <div className="settings-row-label">
                  <strong>{t("min")}</strong>
                  <span>{fillTemplate(t("memoryRange"), { min: String(memoryFloor), max: String(memoryCeiling) })}</span>
                </div>
                <div className="settings-control">
                  <MemoryField
                    value={draft.minMemoryMb}
                    min={memoryFloor}
                    max={Math.max(draft.maxMemoryMb, memoryFloor)}
                    onChange={(value) => patch({ minMemoryMb: value })}
                  />
                </div>
              </div>

              <div className="settings-row">
                <div className="settings-row-label"><strong>{t("max")}</strong></div>
                <div className="settings-control">
                  <MemoryField
                    value={draft.maxMemoryMb}
                    min={Math.min(draft.minMemoryMb, memoryCeiling)}
                    max={memoryCeiling}
                    onChange={(value) => patch({ maxMemoryMb: value })}
                  />
                </div>
              </div>

              <div className="settings-row" style={{ display: "block" }}>
                <div className="settings-row-label" style={{ marginBottom: 10 }}>
                  <strong>{t("jvm")}</strong>
                  <span>{t("javaWarn")}</span>
                </div>
                <textarea
                  className="settings-textarea"
                  value={draft.jvmArgs}
                  spellCheck={false}
                  onChange={(event) => patch({ jvmArgs: event.target.value })}
                />
              </div>
            </section>
          )}

          {section === "display" && (
            <section className="settings-section">
              <h2>{t("navDisplay")}</h2>
              <p className="settings-lede">{t("ledeDisplay")}</p>

              <div className="settings-row">
                <div className="settings-row-label"><strong>{t("resolution")}</strong></div>
                <div className="settings-control">
                  <div className="resolution">
                    <input type="number" value={draft.width} onChange={(event) => patch({ width: Number(event.target.value) })} />
                    <span>×</span>
                    <input type="number" value={draft.height} onChange={(event) => patch({ height: Number(event.target.value) })} />
                  </div>
                </div>
              </div>

              <div className="settings-row">
                <div className="settings-row-label"><strong>{t("fullscreen")}</strong></div>
                <div className="settings-control">
                  <Toggle checked={draft.fullscreen} label={t("fullscreen")} onChange={(value) => patch({ fullscreen: value })} />
                </div>
              </div>

              <div className="settings-row" style={{ display: "block" }}>
                <div className="settings-row-label" style={{ marginBottom: 10 }}>
                  <strong>{t("game")}</strong>
                </div>
                <textarea
                  className="settings-textarea"
                  value={draft.gameArgs}
                  spellCheck={false}
                  onChange={(event) => patch({ gameArgs: event.target.value })}
                />
              </div>
            </section>
          )}

          {section === "backups" && (
            <section className="settings-section">
              <h2>{t("navBackups")}</h2>
              <p className="settings-lede">{t("ledeBackups")}</p>

              <div className="settings-row">
                <div className="settings-row-label"><strong>{t("autoBackup")}</strong></div>
                <div className="settings-control">
                  <Toggle checked={draft.autoBackup} label={t("autoBackup")} onChange={(value) => patch({ autoBackup: value })} />
                </div>
              </div>

              <div className="settings-row">
                <div className="settings-row-label"><strong>{t("interval")}</strong></div>
                <div className="settings-control">
                  <input
                    type="number"
                    min={1}
                    max={720}
                    value={draft.backupIntervalHours}
                    onChange={(event) => patch({ backupIntervalHours: Number(event.target.value) })}
                  />
                </div>
              </div>

              <div className="settings-row">
                <div className="settings-row-label"><strong>{t("retention")}</strong></div>
                <div className="settings-control">
                  <input
                    type="number"
                    min={1}
                    max={50}
                    value={draft.backupRetention}
                    onChange={(event) => patch({ backupRetention: Number(event.target.value) })}
                  />
                </div>
              </div>
            </section>
          )}

          {section === "folders" && (
            <section className="settings-section">
              <h2>{t("navFolders")}</h2>
              <p className="settings-lede">{t("ledeFolders")}</p>
              <div className="settings-folder-grid">
                <button type="button" onClick={() => void invoke("open_folder", { kind: "game" })}>{t("gameFolder")}</button>
                <button type="button" onClick={() => void invoke("open_folder", { kind: "mods" })}>{t("modsFolder")}</button>
                <button type="button" onClick={() => void invoke("open_folder", { kind: "shaders" })}>{t("shadersFolder")}</button>
                <button type="button" onClick={() => void invoke("open_folder", { kind: "resourcepacks" })}>{t("packsFolder")}</button>
                <button type="button" onClick={() => void invoke("open_folder", { kind: "saves" })}>{t("worldsFolder")}</button>
                <button type="button" onClick={() => void invoke("open_folder", { kind: "logs" })}>{t("logs")}</button>
              </div>
            </section>
          )}

          {section === "about" && (
            <section className="settings-section">
              <h2>{t("navAbout")}</h2>
              <p className="settings-lede">{t("ledeAbout")}</p>

              <div className="settings-row">
                <div className="settings-row-label">
                  <strong>{t("repair")}</strong>
                  {repair && (
                    <span>
                      {repair.ready
                        ? t("repairDone")
                        : `${t("repairProgress")}: ${
                            repair.currentStep ? t(`step_${repair.currentStep}`) : ""
                          } ${
                            currentStep ? t(currentStep.status) : ""
                          }`}
                    </span>
                  )}
                </div>
                <div className="settings-control">
                  <button type="button" className="text-link" onClick={() => void runRepair()}>
                    {t("repair")}
                  </button>
                </div>
              </div>

              <div className="settings-row">
                <div className="settings-row-label">
                  <strong>{t("dhTitle")}</strong>
                  <span>{t("dhHint")}</span>
                  {dhStatus && <span>{dhStatus}</span>}
                  {dhBusy && dhProgress && (
                    <div className="dh-progress" role="status" aria-live="polite">
                      <div className="install-head">
                        <span>{dhProgress.stage === "download" ? t("dhDownloading") : t("dhInstalling")}</span>
                        <span className="install-percent">{dhPercent}%</span>
                      </div>
                      <div className="install-track">
                        <i style={{ width: `${Math.max(2, dhPercent)}%` }} />
                      </div>
                    </div>
                  )}
                </div>
                <div className="settings-control">
                  <button
                    type="button"
                    className="text-link"
                    disabled={dhBusy}
                    onClick={() => void forceDistantHorizons()}
                  >
                    {dhBusy ? t("dhBusy") : t("dhButton")}
                  </button>
                </div>
              </div>

              <p className="settings-version">
                {t("windowTitle")} v{boot?.launcherVersion} · Minecraft {boot?.runtime.minecraft.version} · NeoForge{" "}
                {boot?.runtime.neoforge.version} · Java {boot?.runtime.javaMajor}
              </p>
            </section>
          )}
        </div>
      </div>

      <footer className="settings-footer">
        <span className="settings-status">{status || error}</span>
        <div className="settings-buttons">
          <button type="button" className="text-link" onClick={() => void getCurrentWindow().close()}>
            {t("close")}
          </button>
          <button type="button" className="solid-button" onClick={() => void save()}>
            {t("save")}
          </button>
        </div>
      </footer>
    </main>
  );
}
