/**
 * Photos' uploads, as icloud.com shows them: a panel that slides in at the right with the files
 * on their way — each with its own picture, how much has gone, Pending with a way to stop it —
 * and, at the end, what did not go and why ("Duplicate item."), until Done slides it away. A
 * clean finish goes by itself after a moment.
 */
import { useI18n, type Words } from "../../lib/i18n";
import { Progress, Spinner } from "../../components/Spinner";
import { memo, useEffect, useState, useSyncExternalStore } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { Check, CloudAlert, CloudUpload, Info, X } from "lucide-react";
import { icon } from "../../components/icon";
import type { UploadEvent } from "../../lib/ipc";

const ended = (u: UploadEvent) => u.state === "done" || u.state === "failed" || u.state === "cancelled";

/**
 * The uploads as their events come, laid in once a frame. Each event used to copy the whole map
 * and draw the whole Photos screen again: an import of ten thousand files was ten thousand
 * events, each copying a map as large as everything before it (quadratic) and redrawing the
 * 4,000-line screen, in every frame of the import. Now events wait in `pending` until the next
 * frame, the map changes in place, and only the panel, which subscribes here, draws again.
 */
export class UploadStore {
  private all = new Map<string, UploadEvent>();
  private pending = new Map<string, UploadEvent>();
  private frame = 0;
  private listeners = new Set<() => void>();
  /** Every upload, in the order each first came: what the panel draws, one array a frame. */
  private shown: UploadEvent[] = [];

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => void this.listeners.delete(listener);
  };
  list = (): UploadEvent[] => {
    this.settle();
    return this.shown;
  };
  /** One event; a finished upload never goes back, as events can pass each other. */
  add(u: UploadEvent) {
    const before = this.pending.get(u.id) ?? this.all.get(u.id);
    if (before && ended(before)) return;
    this.pending.set(u.id, u);
    // A window put away gets no frames; whatever reads the uploads settles them first (list).
    if (!this.frame)
      this.frame = requestAnimationFrame(() => {
        this.frame = 0;
        if (this.settle()) this.listeners.forEach((l) => l());
      });
  }
  clear() {
    this.pending.clear();
    if (this.all.size === 0) return;
    this.all.clear();
    this.shown = [];
    this.listeners.forEach((l) => l());
  }
  /** What came since the last frame laid in; whether anything did. */
  private settle(): boolean {
    if (this.pending.size === 0) return false;
    for (const [id, u] of this.pending) this.all.set(id, u);
    this.pending.clear();
    this.shown = [...this.all.values()];
    return true;
  }
}

/** With the system's decimal mark: "2.3 MB", "2,3 MB". */
const bytes = (n: number) => {
  const as = (value: number, places: number, unit: string) => `${value.toLocaleString(undefined, { minimumFractionDigits: places, maximumFractionDigits: places })} ${unit}`;
  if (n < 1024) return `${n} B`;
  if (n < 1024 ** 2) return as(n / 1024, n < 10 * 1024 ? 1 : 0, "KB");
  return n < 1024 ** 3 ? as(n / 1024 ** 2, 1, "MB") : as(n / 1024 ** 3, 2, "GB");
};

const items = ({ t, plural }: Words, n: number) => t(`photos.upItem${plural(n)}`, { count: n.toLocaleString() });

/** The file's own picture, made small by the app; a plain glyph for what cannot be drawn. */
function Thumb({ id }: { id: string }) {
  const [broken, setBroken] = useState(false);
  if (broken) return <span className="px-up-thumb is-blank" aria-hidden="true" />;
  return (
    <img
      className="px-up-thumb"
      src={convertFileSrc(`up/${id}`, "quince")}
      alt=""
      loading="lazy"
      decoding="async"
      draggable={false}
      onError={() => setBroken(true)}
    />
  );
}

/**
 * One file's row. Drawn again only when its own event changed: with every row drawn again each
 * frame, an import of thousands spent its frames on rows that had not moved.
 */
const Row = memo(function Row({ u, cancel }: { u: UploadEvent; cancel: (ids: string[], batch?: string) => Promise<void> }) {
  const { t } = useI18n();
  return (
    <li className={`px-up-row is-${u.state}`}>
      <Thumb id={u.id} />
      <span className="px-up-text">
        <span className="px-up-name">{u.name}</span>
        <span className="px-up-sub">
          {u.state === "failed"
            ? u.error ?? t("photos.notUploaded")
            : u.state === "cancelled"
              ? t("photos.stopped")
              : u.state === "done"
                ? bytes(u.total)
                : u.state === "verifying"
                  ? t("photos.processing")
                  : t("photos.sentOf", { sent: bytes(u.sent), total: bytes(u.total) })}
        </span>
      </span>
      <span className="px-up-end">
        {u.state === "waiting" && (
          <>
            <span className="px-up-pending">{t("photos.pending")}</span>
            <button className="icon-button small round px-up-stop" aria-label={t("photos.stopName", { name: u.name })} title={t("photos.stop")} onClick={() => void cancel([u.id])}>
              <X {...icon("sm")} aria-hidden="true" />
            </button>
          </>
        )}
        {(u.state === "sending" || u.state === "verifying") && <Spinner label={t("photos.uploading")} />}
        {u.state === "done" && <Check {...icon("md")} className="px-up-ok" aria-label={t("photos.uploaded")} />}
        {u.state === "failed" && <Info {...icon("md")} className="px-up-why" aria-label={u.error ?? t("photos.notUploaded")} />}
      </span>
    </li>
  );
});

export function UploadPanel({
  store,
  cancel,
  onDismiss,
}: {
  store: UploadStore;
  cancel: (ids: string[], batch?: string) => Promise<void>;
  onDismiss: () => void;
}) {
  const words = useI18n();
  const { t } = words;
  const uploads = useSyncExternalStore(store.subscribe, store.list);
  const files = uploads.filter((u) => !u.folder && u.state !== "planned");
  const active = files.some((u) => !ended(u));
  const failed = files.filter((u) => u.state === "failed");
  const cancelled = files.filter((u) => u.state === "cancelled").length;
  const total = files.reduce((n, u) => n + u.total, 0);
  const sent = files.reduce((n, u) => n + (u.state === "done" ? u.total : u.sent), 0);
  // The bar only ever goes forward: events arrive out of order, and a bar that steps back reads
  // as something gone wrong.
  const [most, setMost] = useState(0);
  const percent = Math.max(files.length === 0 ? 0 : most, total ? sent / total : 0);
  if (percent !== most) setMost(percent);
  const processing = active && files.every((u) => ended(u) || u.state === "verifying");

  // Gone at once, as it came: a panel the window's height sliding was a large layer moving,
  // the kind WebKitGTK on Hyprland flickers.
  const close = onDismiss;

  // A clean finish goes by itself; anything that did not go waits to be read.
  useEffect(() => {
    if (files.length === 0 || active || failed.length) return undefined;
    const t = window.setTimeout(close, 4000);
    return () => window.clearTimeout(t);
  }, [files.length, active, failed.length, close]);

  if (files.length === 0) return null;
  const done = files.length - failed.length - cancelled;
  const title = active
    ? processing
      ? t("photos.finalizing")
      : t("photos.uploadingTo", { items: items(words, files.length) })
    : failed.length
      ? failed.length === files.length
        ? t("photos.allNotUploaded", { items: items(words, failed.length) })
        : t("photos.someNotUploaded", { count: failed.length, items: items(words, files.length) })
      : cancelled && !done
        ? t("photos.uploadStopped")
        : t("photos.uploadedItems", { items: items(words, done) });
  const batches = [...new Set(files.filter((u) => !ended(u)).map((u) => u.batch))];

  return (
    <aside className="px-up" aria-label={t("ui.uploads")} aria-live="polite">
      <header className="px-up-head">
        {active ? (
          <button className="link px-up-link" onClick={() => batches.forEach((b) => void cancel([], b))}>
            {t("photos.stopUpload")}
          </button>
        ) : (
          <button className="link px-up-link" onClick={close}>
            {t("photos.done")}
          </button>
        )}
      </header>
      <div className="px-up-hero">
        {active ? (
          <CloudUpload {...icon("xl")} className="px-up-icon" aria-hidden="true" />
        ) : failed.length ? (
          <CloudAlert {...icon("xl")} className="px-up-icon" aria-hidden="true" />
        ) : (
          <Check {...icon("xl")} className="px-up-icon" aria-hidden="true" />
        )}
        <h2 className="px-up-title">{title}</h2>
        {active && (
          <Progress value={percent} label={t("ui.uploadedSoFar")} className="px-up-bar" />
        )}
      </div>
      <ul className="px-up-rows">
        {(active ? files : [...failed, ...files.filter((u) => u.state !== "failed")]).map((u) => (
          <Row key={u.id} u={u} cancel={cancel} />
        ))}
      </ul>
    </aside>
  );
}
