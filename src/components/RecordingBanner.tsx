/**
 * Settings' line while a recording for a report runs, on every pane. Kept apart from the
 * report sheet (ReportProblem.tsx), which is loaded only when it is opened.
 */
import { useI18n } from "../lib/i18n";
import type { RecordStatus } from "../lib/ipc";

/** Minutes left, rounded up: "1 min" until the last second. */
export function minutesLeft(status: RecordStatus): number {
  return Math.max(1, Math.ceil((status.secondsLeft ?? 0) / 60));
}

/** Settings' line while a recording runs: what it is, the time left, and Stop. */
export function RecordingBanner({
  status,
  onStop,
}: {
  status: RecordStatus;
  onStop: () => void;
}) {
  const { t } = useI18n();
  const left = status.secondsLeft == null ? null : minutesLeft(status);
  return (
    <div className="report-banner" role="status">
      <span className="report-dot" aria-hidden="true" />
      <span className="report-banner-text">
        <span className="report-banner-title">{t("report.recording")}</span>
        {left != null && (
          <span className="report-banner-sub">
            {left === 1
              ? t("report.minutesLeftOne")
              : t("report.minutesLeftMany", { count: left })}
          </span>
        )}
      </span>
      <button className="quiet" onClick={onStop}>
        {t("report.stop")}
      </button>
    </div>
  );
}
