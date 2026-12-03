/**
 * Report a Problem, from Settings: what went wrong in a sentence, an optional recording while
 * the person makes it happen again, then every word that will be included, shown before
 * anything is saved. Save writes one zip to the Skykeep folder in Downloads, shows it in the
 * file manager and opens GitHub's bug form filled in (report.rs); the person drags the zip in.
 * Nothing is sent by Skykeep.
 *
 * A recording outlives the sheet: it closes while the person reproduces the problem, a line in
 * Settings says it is recording with Stop beside it, and the sheet opens again where it was.
 */
import { useEffect, useRef, useState } from "react";
import { Portal } from "./Portal";
import { Picker } from "./Picker";
import { Glyph } from "./Glyph";
import { useModalFocus } from "../lib/focus";
import { useI18n } from "../lib/i18n";
import { reportApi, messageOf, type RecordStatus, type ReportPart } from "../lib/ipc";

/** The parts of Skykeep the bug form's "Which app" lists, by key; report.rs names each as the
 *  form does, and each is shown here in the reader's language. */
export const AREAS = [
  "notes", "reminders", "calendar", "contacts", "drive", "photos", "signIn", "sync", "folders", "install", "other",
] as const;

type Step = "describe" | "review" | "saved";

/** What was written, kept while the sheet is closed for a recording. */
const draft = { area: "", summary: "" };

export function ReportSheet({
  recording,
  onRecord,
  onSaved,
  onClose,
}: {
  recording: RecordStatus | null;
  /** Start recording: the sheet closes while the person reproduces it. */
  onRecord: () => void;
  /** Saved: a recording for the report has ended with it. */
  onSaved: () => void;
  onClose: () => void;
}) {
  const { t } = useI18n();
  const sheetRef = useRef<HTMLDivElement | null>(null);
  useModalFocus(sheetRef);
  const [area, setArea] = useState(draft.area);
  const [summary, setSummary] = useState(draft.summary);
  const [step, setStep] = useState<Step>("describe");
  const [parts, setParts] = useState<ReportPart[]>([]);
  // One file unfolded at a time, the report's own first, as Licences unfolds its texts.
  const [shownPart, setShownPart] = useState<string | null>("report.txt");
  const [saved, setSaved] = useState<string | null>(null);
  const [path, setPath] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  useEffect(() => {
    draft.area = area;
    draft.summary = summary;
  }, [area, summary]);
  const ready = area !== "" && summary.trim() !== "";
  const finish = () => {
    if (step === "saved") {
      draft.area = "";
      draft.summary = "";
    }
    onClose();
  };
  const run = (work: () => Promise<void>) => {
    setBusy(true);
    setProblem(null);
    work()
      .catch((e) => setProblem(messageOf(e)))
      .finally(() => setBusy(false));
  };
  const review = () =>
    run(async () => {
      setParts(await reportApi.prepare(area, summary.trim()));
      setStep("review");
    });
  const save = () =>
    run(async () => {
      const done = await reportApi.save();
      setSaved(done.fileName);
      setPath(done.path);
      setStep("saved");
      onSaved();
    });

  return (
    <Portal>
      <div className="modal-veil" onClick={finish}>
        <div
          ref={sheetRef}
          className="modal-sheet report-sheet"
          role="dialog"
          aria-modal="true"
          aria-labelledby="report-title"
          onClick={(e) => e.stopPropagation()}
          onKeyDown={(e) => {
            if (e.key === "Escape") {
              e.stopPropagation();
              finish();
            }
          }}
        >
          {step === "describe" && (
            <>
              <h2 id="report-title">{t("report.title")}</h2>
              <div className="report-field">
                <span className="report-label" aria-hidden="true">{t("report.area")}</span>
                <Picker
                  label={t("report.area")}
                  value={area}
                  options={[
                    { value: "", label: t("report.areaChoose"), disabled: true },
                    ...AREAS.map((key) => ({ value: key, label: t(`report.areas.${key}`) })),
                  ]}
                  onChange={setArea}
                />
              </div>
              <label className="report-field">
                <span className="report-label">{t("report.summary")}</span>
                <input
                  className="field"
                  value={summary}
                  maxLength={300}
                  placeholder={t("report.summaryPlaceholder")}
                  onChange={(e) => setSummary(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" && ready && !busy) review();
                  }}
                />
              </label>
              <div className="report-record">
                <span className="settings-stack">
                  <span className="report-label">{t("report.recordTitle")}</span>
                  <span className="settings-hint report-hint">{t("report.recordHint")}</span>
                </span>
                {recording?.on ? (
                  <span className="report-on">{t("report.recording")}</span>
                ) : (
                  <button className="quiet" onClick={onRecord} disabled={busy}>
                    {t("report.record")}
                  </button>
                )}
              </div>
              {problem && <p className="report-problem" role="alert">{problem}</p>}
              <div className="sheet-actions">
                <button className="quiet" onClick={finish}>
                  {t("common.cancel")}
                </button>
                <button className="primary" disabled={!ready || busy} onClick={review}>
                  {t("report.review")}
                </button>
              </div>
            </>
          )}
          {step === "review" && (
            <>
              <h2 id="report-title">{t("report.reviewTitle")}</h2>
              <p className="report-intro">{t("report.reviewHint")}</p>
              <ul className="report-parts" aria-label={t("report.reviewTitle")}>
                {parts.map((p) => {
                  const unfolded = shownPart === p.name;
                  return (
                    <li key={p.name}>
                      <button
                        className="licences-row report-part"
                        aria-expanded={unfolded}
                        onClick={() => setShownPart(unfolded ? null : p.name)}
                      >
                        <Glyph name="chevron" className="licences-chevron" />
                        <span>{p.name}</span>
                      </button>
                      {unfolded && (
                        <pre className="report-text" tabIndex={0}>
                          {p.text}
                        </pre>
                      )}
                    </li>
                  );
                })}
              </ul>
              {problem && <p className="report-problem" role="alert">{problem}</p>}
              <div className="sheet-actions">
                <button className="quiet" onClick={() => setStep("describe")} disabled={busy}>
                  {t("report.back")}
                </button>
                <button className="primary" autoFocus onClick={save} disabled={busy}>
                  {t("report.save")}
                </button>
              </div>
            </>
          )}
          {step === "saved" && (
            <>
              <h2 id="report-title">{t("report.savedTitle")}</h2>
              <p className="report-intro">{t("report.saved", { file: saved ?? "" })}</p>
              {problem && <p className="report-problem" role="alert">{problem}</p>}
              <div className="sheet-actions">
                <button
                  className="quiet"
                  onClick={() => path && void reportApi.reveal(path).catch((e) => setProblem(messageOf(e)))}
                >
                  {t("common.showInFolder")}
                </button>
                <button className="primary" autoFocus onClick={finish}>
                  {t("common.done")}
                </button>
              </div>
            </>
          )}
        </div>
      </div>
    </Portal>
  );
}

/** Minutes left, rounded up: "1 min" until the last second. */
export function minutesLeft(status: RecordStatus): number {
  return Math.max(1, Math.ceil((status.secondsLeft ?? 0) / 60));
}

/** Settings' line while a recording runs: what it is, the time left, and Stop. */
export function RecordingBanner({ status, onStop }: { status: RecordStatus; onStop: () => void }) {
  const { t } = useI18n();
  const left = status.secondsLeft == null ? null : minutesLeft(status);
  return (
    <div className="report-banner" role="status">
      <span className="report-dot" aria-hidden="true" />
      <span className="report-banner-text">
        <span className="report-banner-title">{t("report.recording")}</span>
        {left != null && (
          <span className="report-banner-sub">
            {left === 1 ? t("report.minutesLeftOne") : t("report.minutesLeftMany", { count: left })}
          </span>
        )}
      </span>
      <button className="quiet" onClick={onStop}>
        {t("report.stop")}
      </button>
    </div>
  );
}
