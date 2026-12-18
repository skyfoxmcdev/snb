import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { IconClose, IconShield } from "./Icons";
import { errorMessage, errorText, fillTemplate } from "../i18n";
import type { GuardFinding, GuardPayload, Lang } from "../types";

interface ShieldPanelProps {
  lang: Lang;
  t: (key: string) => string;
  onClose: () => void;
}

const SEVERITY_RANK: Record<string, number> = { critical: 0, high: 1, medium: 2, low: 3 };

const QUARANTINE_KEYS: Record<string, string> = {
  "Modifié depuis l'installation": "guardFinding_mod_modified_title",
  "Mod non vérifié": "guardFinding_unverified_mod_title",
  "Argument de lancement non sûr": "guardFinding_unsafe_jvm_argument_title",
  "Textures de base transparentes (X-Ray)": "guardFinding_xray_textures_title",
  "Banned by the server": "guardRule_server_banned_name",
  "Banned mod id": "guardRule_server_banned_mod",
  "Banned file hash": "guardRule_server_banned_hash",
  "X-Ray resource pack": "guardRule_builtin_xray_pack",
  "Fullbright / Night vision pack": "guardRule_builtin_fullbright_pack",
  "See-through shader": "guardRule_builtin_xray_shader",
  "Fullbright shader": "guardRule_builtin_fullbright_shader",
  "Cheat menu": "guardRule_builtin_cheatmenu",
  "World Downloader": "guardRule_builtin_worlddownloader",
  "Auto Clicker": "guardRule_builtin_autoclicker",
};

/** Localizes backend guard findings, whose stored titles are not language-neutral. */
function findingTitle(finding: GuardFinding, t: (key: string) => string): string {
  switch (finding.code) {
    case "mod_modified":
      return t("guardFinding_mod_modified_title");
    case "unverified_mod":
      return t("guardFinding_unverified_mod_title");
    case "xray_textures":
      return t("guardFinding_xray_textures_title");
    case "unsafe_jvm_argument":
      return t("guardFinding_unsafe_jvm_argument_title");
    case "matched_rule": {
      const key = `guardRule_${(finding.ruleId || "").replace(/[^a-zA-Z0-9]+/g, "_")}`;
      const translated = t(key);
      return translated === key ? finding.title : translated;
    }
    default:
      return finding.title;
  }
}

function findingDetail(finding: GuardFinding, t: (key: string) => string): string {
  switch (finding.code) {
    case "mod_modified":
      return t("guardFinding_mod_modified_detail");
    case "unverified_mod":
      return t("guardFinding_unverified_mod_detail");
    case "xray_textures":
      return fillTemplate(t("guardFinding_xray_textures_detail"), { evidence: finding.matched || "" });
    case "unsafe_jvm_argument":
      return t("guardFinding_unsafe_jvm_argument_detail");
    case "matched_rule":
      return finding.location === "resourcepacks" || finding.location === "shaderpacks"
        ? t("guardFinding_matched_rule_pack_detail")
        : t("guardFinding_matched_rule_mod_detail");
    default:
      return finding.detail;
  }
}

function quarantineReason(reason: string, t: (key: string) => string): string {
  const key = QUARANTINE_KEYS[reason];
  return key ? t(key) : reason;
}

function statusOf(payload: GuardPayload | null): string {
  if (!payload) return "loading";
  if (payload.report.blocking) return "blocked";
  return payload.report.status;
}

/**
 * Client-side integrity panel. All work happens through the Rust guard
 * commands: nothing is uploaded and only the launcher's own instance is read.
 */
export function ShieldPanel({ lang, t, onClose }: ShieldPanelProps) {
  const [payload, setPayload] = useState<GuardPayload | null>(null);
  const [busy, setBusy] = useState<"scan" | "quarantine" | "restore" | null>("scan");
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const apply = useCallback((next: GuardPayload) => {
    setPayload(next);
    setError(null);
  }, []);

  const scan = useCallback(async () => {
    setBusy("scan");
    setNotice(null);
    try {
      apply(await invoke<GuardPayload>("anticheat_scan"));
    } catch (cause) {
      setError(errorMessage(t, cause));
    } finally {
      setBusy(null);
    }
  }, [apply, t]);

  useEffect(() => {
    void scan();
  }, [scan]);

  const quarantine = async () => {
    setBusy("quarantine");
    setNotice(null);
    try {
      apply(await invoke<GuardPayload>("anticheat_quarantine"));
      setNotice(t("guardQuarantined"));
    } catch (cause) {
      setError(errorMessage(t, cause));
    } finally {
      setBusy(null);
    }
  };

  const restore = async (id: string) => {
    setBusy("restore");
    setNotice(null);
    try {
      apply(await invoke<GuardPayload>("anticheat_restore", { id }));
      setNotice(t("guardRestored"));
    } catch (cause) {
      setError(errorMessage(t, cause));
    } finally {
      setBusy(null);
    }
  };

  const exportReport = async () => {
    try {
      const path = await invoke<string | null>("anticheat_export", { language: lang });
      if (path) setNotice(t("guardExported"));
    } catch (cause) {
      setError(errorMessage(t, cause));
    }
  };

  const copyReport = async () => {
    if (!payload) return;
    try {
      await navigator.clipboard.writeText(JSON.stringify(payload.report, null, 2));
      setNotice(t("guardCopied"));
    } catch {
      setError(errorText(t, "clipboard_unavailable"));
    }
  };

  const status = statusOf(payload);
  const report = payload?.report;
  const findings: GuardFinding[] = report
    ? [...report.findings].sort(
        (a, b) => (SEVERITY_RANK[a.severity] ?? 9) - (SEVERITY_RANK[b.severity] ?? 9),
      )
    : [];
  const locale = lang === "fr" ? "fr-FR" : "en-GB";
  const statusLabel =
    status === "clean"
      ? t("guardStatusClean")
      : status === "warnings"
        ? t("guardStatusWarnings")
        : status === "blocked"
          ? t("guardStatusBlocked")
          : status === "violations"
            ? t("guardStatusViolations")
            : t("guardLoading");

  return (
    <div className="library-layer" role="dialog" aria-modal="true" aria-label={t("guard")}>
      <div className="library-scrim" onClick={onClose} />
      <section className="library-panel library-panel--guard">
        <header className="library-head">
          <div className="guard-head">
            <span className={`guard-emblem guard-emblem--${status}`}>
              <IconShield size={24} />
            </span>
            <div>
              <p className="menu-eyebrow">{t("guardEyebrow")}</p>
              <h2>{statusLabel}</h2>
              <p className="guard-sub">
                {report
                  ? `${t("guardScore")} ${report.score} · ${t("guardRules")} ${report.rulesVersion} · ${t(
                      `guardPolicy_${report.enforcement}`,
                    )}`
                  : t("guardLoading")}
              </p>
            </div>
          </div>
          <button type="button" className="ghost-button" onClick={onClose} aria-label={t("close")}>
            <IconClose size={18} />
          </button>
        </header>

        <div className="library-actions">
          <button type="button" className="solid-button" disabled={busy !== null} onClick={() => void scan()}>
            {busy === "scan" ? t("guardScanning") : t("guardRescan")}
          </button>
          {report?.blocking && (
            <button
              type="button"
              className="text-link text-link--danger"
              disabled={busy !== null}
              onClick={() => void quarantine()}
            >
              {t("guardQuarantine")}
            </button>
          )}
          <button type="button" className="text-link" disabled={!report} onClick={() => void exportReport()}>
            {t("guardExport")}
          </button>
          <button type="button" className="text-link" disabled={!report} onClick={() => void copyReport()}>
            {t("guardCopy")}
          </button>
        </div>

        <div className="guard-body">
          {report && (
            <div className="guard-stats">
              <span>
                {report.modsScanned} {t("guardMods")}
              </span>
              <span>
                {report.disabledScanned} {t("guardDisabled")}
              </span>
              <span>
                {report.packsScanned} {t("guardPacks")}
              </span>
              <span>
                {report.shadersScanned} {t("guardShaders")}
              </span>
              <span>
                {report.trusted} {t("guardTrusted")}
              </span>
              <span>
                {report.unverified} {t("guardUnverified")}
              </span>
              <span>{report.durationMs} ms</span>
            </div>
          )}

          {error && <p className="catalog-error">{error}</p>}
          {notice && <p className="guard-notice">{notice}</p>}

          {report && findings.length === 0 && <p className="library-empty">{t("guardNoFindings")}</p>}

          {findings.map((finding) => (
            <div
              className={`guard-row guard-row--${finding.severity}`}
              key={`${finding.ruleId}-${finding.code}-${finding.target}`}
            >
              <div className="guard-row-head">
                <span className={`guard-chip guard-chip--${finding.severity}`}>
                  {t(`guardSeverity_${finding.severity}`)}
                </span>
                <strong>{findingTitle(finding, t)}</strong>
              </div>
              <p>
                {finding.target} · {t(`guardCat_${finding.category}`)} · {finding.location}
              </p>
              <p className="row-description">{findingDetail(finding, t)}</p>
              {finding.matched && <p className="guard-matched">{finding.matched}</p>}
            </div>
          ))}

          {payload && payload.quarantine.length > 0 && (
            <>
              <h3 className="guard-section">{t("guardQuarantineTitle")}</h3>
              {payload.quarantine.map((entry) => (
                <div className="library-row" key={entry.id}>
                  <div>
                    <strong>{entry.fileName}</strong>
                    <p>
                      {quarantineReason(entry.reason, t)} ·{" "}
                      {new Date(entry.quarantinedAtMs).toLocaleString(locale)}
                    </p>
                  </div>
                  <button
                    type="button"
                    className="text-link"
                    disabled={busy !== null}
                    onClick={() => void restore(entry.id)}
                  >
                    {t("guardRestore")}
                  </button>
                </div>
              ))}
            </>
          )}

          {payload && payload.history.length > 0 && (
            <>
              <h3 className="guard-section">{t("guardHistory")}</h3>
              <div className="guard-history">
                {payload.history.slice(0, 6).map((entry) => (
                  <span
                    className={`guard-history-item guard-history-item--${entry.status}`}
                    key={`${entry.scannedAtMs}-${entry.rulesVersion}`}
                  >
                    {new Date(entry.scannedAtMs).toLocaleTimeString(locale)} ·{" "}
                    {t(`guardHistoryStatus_${entry.status}`)} · {entry.findings}
                  </span>
                ))}
              </div>
            </>
          )}


        </div>
      </section>
    </div>
  );
}
