/**
 * Adjust Date and Time, as icloud.com's: the photo, the timezone the times are in, the original
 * date, and the one to give it — to the second. Save only once it is a different, real date.
 */
import { pad2 } from "../../lib/when";
import { useI18n } from "../../lib/i18n";
import { useEffect, useRef, useState } from "react";
import { useModalFocus } from "../../lib/focus";
import { X } from "lucide-react";
import { icon } from "../../components/icon";
import { pictureSrc, type Photo } from "../../lib/ipc";
import { DateField } from "../../components/DateField";
import { TimeField } from "../../components/TimeField";

/** A moment as the fields take it, in this computer's own time: its day and its clock. */
const local = (seconds: number) => {
  const d = new Date(seconds * 1000);
  return { day: `${d.getFullYear()}-${pad2(d.getMonth() + 1)}-${pad2(d.getDate())}`, h: d.getHours(), m: d.getMinutes(), s: d.getSeconds() };
};
/** "GMT+05:30", as icloud.com names the zone. */
const zone = () => {
  const m = -new Date().getTimezoneOffset();
  return `GMT${m >= 0 ? "+" : "−"}${pad2(Math.floor(Math.abs(m) / 60))}:${pad2(Math.abs(m) % 60)}`;
};

export function AdjustDate({ photo, onSave, onClose }: { photo: Photo; onSave: (takenAt: number) => void; onClose: () => void }) {
  const { dateLocale, t, withHourCycle } = useI18n();
  const sheetRef = useRef<HTMLFormElement | null>(null);
  useModalFocus(sheetRef);
  const [value, setValue] = useState(() => local(photo.takenAt));
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      // A date field's month open takes Escape first.
      if (e.key !== "Escape" || document.querySelector(".day-pop")) return;
      e.preventDefault();
      e.stopPropagation();
      onClose();
    };
    window.addEventListener("keydown", key, true);
    return () => window.removeEventListener("keydown", key, true);
  }, [onClose]);
  const [y, mo, d] = value.day.split("-").map(Number);
  const at = new Date(2000, mo - 1, d, value.h, value.m, value.s);
  at.setFullYear(y);
  const ms = at.getTime();
  const next = Number.isNaN(ms) ? null : Math.floor(ms / 1000);
  const changed = next !== null && next !== photo.takenAt && next > -2_208_988_800 && next < 253_402_300_800;
  const shown = new Date(photo.takenAt * 1000).toLocaleString(dateLocale(), withHourCycle({ dateStyle: "medium", timeStyle: "medium" }));
  return (
    <div className="modal-veil" role="presentation" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <form
        ref={sheetRef}
        className="modal-sheet px-sheet"
        role="dialog"
        aria-modal="true"
        aria-label={t("photos.adjustDateTime")}
        onSubmit={(e) => {
          e.preventDefault();
          if (changed && next !== null) onSave(next);
        }}
      >
        <button type="button" className="icon-button small round sheet-close" aria-label={t("ui.close")} onClick={onClose}>
          <X {...icon("md")} aria-hidden="true" />
        </button>
        <h2>{t("photos.adjustDateTime")}</h2>
        <div className="px-dl-pics" aria-hidden="true">
          <img src={pictureSrc(photo.id, "thumb")} alt="" />
        </div>
        <p className="px-date-zone">{t("photos.allTimesIn", { zone: zone() })}</p>
        <div className="px-date-grid">
          <span>{t("photos.original")}</span>
          <output className="px-date-was">{shown}</output>
          <span>{t("photos.adjusted")}</span>
          <span className="px-date-field">
            <DateField
              className="field"
              label={t("calendar.whenDate", { label: t("photos.adjusted") })}
              value={value.day}
              autoFocus
              onChange={(day) => setValue((v) => ({ ...v, day }))}
            />
            <TimeField
              className="field"
              label={t("calendar.whenTime", { label: t("photos.adjusted") })}
              hours={value.h}
              minutes={value.m}
              seconds={value.s}
              onChange={(h, m, s) => setValue((v) => ({ ...v, h, m, s }))}
            />
          </span>
        </div>
        <div className="sheet-actions">
          <button type="button" className="quiet" onClick={onClose}>
            {t("photos.cancel")}
          </button>
          <button type="submit" className="primary" disabled={!changed}>
            {t("photos.save")}
          </button>
        </div>
      </form>
    </div>
  );
}
