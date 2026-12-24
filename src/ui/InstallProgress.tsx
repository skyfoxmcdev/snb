import { errorText } from "../i18n";
import type { InstallReport } from "../types";

interface InstallProgressProps {
  report: InstallReport;
  t: (key: string) => string;
  percent: number | null;
}

export function InstallProgress({ report, t, percent }: InstallProgressProps) {
  const current = report.steps.find((step) => step.id === report.currentStep);
  // The Distant Horizons step reports its phase in `unit` (download or install).
  const stage = current?.progress?.unit;
  const statusLabel =
    stage === "download" ? t("dhDownloading") : stage === "install" ? t("dhInstalling") : "";
  return (
    <section className="install-progress">
      <div className="install-head">
        <span>{report.ready ? t("ready") : report.error ? t("failed") : t("progress")}</span>
        {percent !== null && <span className="install-percent">{percent}%</span>}
      </div>
      <div className="install-track">
        <i
          className={percent === null ? "indeterminate" : ""}
          style={{ width: percent === null ? "18%" : `${Math.max(2, percent)}%` }}
        />
      </div>
      {current && (
        <p className="install-step">
          {t(`step_${current.id}`)} · {statusLabel || t(current.status)}
        </p>
      )}
      {report.error && (
        <p className="inline-error">
          {errorText(t, report.error.code, report.error.params, report.error.detail)}
        </p>
      )}
    </section>
  );
}
