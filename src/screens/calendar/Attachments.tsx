/*
 * An event's attachments, as Calendar lists them in its popover: each file by name and size,
 * opened in the app this computer uses for it. On an event that can be changed, "Add
 * Attachment…" attaches a file chosen in the system's dialog (sent at once, as a note's file
 * is) and each can be taken off (at once here, at Apple behind). Read from Apple when the event
 * opens; nothing drawn for an event with none that can't be changed.
 */
import { useEffect, useState } from "react";
import { X } from "lucide-react";
import { icon } from "../../components/icon";
import { FileGlyph } from "../../components/FileGlyph";
import { Spinner } from "../../components/Spinner";
import { toast } from "../../components/Toast";
import { useI18n } from "../../lib/i18n";
import { icloudSize } from "../../lib/icloudSize";
import { api, messageOf, type EventAttachment } from "../../lib/ipc";
import { pickOpen } from "../../lib/pick";

const extensionOf = (name: string) => (name.includes(".") ? name.split(".").pop() ?? null : null);

export function Attachments({ guid, editable }: {
  guid: string | null | undefined;
  /** Files can be added and taken off: an iCloud event of a calendar that can be changed, not
   *  one day of a repeating event. */
  editable: boolean;
}) {
  const { t, plural } = useI18n();
  const [files, setFiles] = useState<EventAttachment[]>([]);
  const [adding, setAdding] = useState<string[]>([]);
  const [opening, setOpening] = useState<string | null>(null);
  const saved = Boolean(guid && !guid.startsWith("quince:") && !guid.startsWith("pending:"));
  useEffect(() => {
    setFiles([]);
    setAdding([]);
    if (!guid || !saved) return;
    let live = true;
    api.eventAttachments(guid).then((a) => live && setFiles(a), () => {});
    return () => {
      live = false;
    };
  }, [guid, saved]);
  if (!guid || !saved || (files.length === 0 && adding.length === 0 && !editable)) return null;

  const open = (a: EventAttachment) => {
    if (opening) return;
    setOpening(a.id);
    api.eventAttachmentOpen(guid, a.id)
      .catch((e) => toast({ message: messageOf(e), tone: "error" }))
      .finally(() => setOpening(null));
  };
  const add = async () => {
    const paths = await pickOpen({ title: t("calendar.attachments.choose"), multiple: true });
    if (!paths) return;
    // One after another, each shown as it goes: one refused leaves the rest to go in.
    for (const path of paths) {
      const name = path.split(/[\\/]/).pop() ?? path;
      setAdding((a) => [...a, name]);
      const attached = await api.eventAttachFile(guid, path).catch((e: unknown) => {
        toast({ message: messageOf(e), tone: "error" });
        return null;
      });
      if (attached) setFiles(attached);
      setAdding((a) => a.filter((_, i) => i !== a.indexOf(name)));
    }
  };
  const remove = (a: EventAttachment) => {
    setFiles((f) => f.filter((x) => x.id !== a.id));
    api.eventDetach(guid, a.id, a.name).catch((e) => {
      setFiles((f) => (f.some((x) => x.id === a.id) ? f : [...f, a]));
      toast({ message: messageOf(e), tone: "error" });
    });
  };
  const count = files.length + adding.length;
  return (
    <section className="cx-attachments" aria-label={t("calendar.attachments.title")}>
      {count > 0 && (
        <h4 className="cx-guests-head">{t(`calendar.attachments.count${plural(count)}`, { count })}</h4>
      )}
      {count > 0 && (
        <ul className="cx-attachment-list">
          {files.map((a) => (
            <li key={a.id} className="cx-attachment">
              <button
                type="button"
                className="cx-attachment-open"
                title={t("calendar.attachments.open", { name: a.name })}
                aria-label={t("calendar.attachments.open", { name: a.name })}
                onClick={() => open(a)}
              >
                <FileGlyph kind="FILE" extension={extensionOf(a.name)} />
                <span className="cx-attachment-name">{a.name}</span>
                {opening === a.id ? (
                  <Spinner small />
                ) : (
                  a.size !== null && <span className="cx-attachment-size">{icloudSize(a.size)}</span>
                )}
              </button>
              {editable && (
                <button
                  type="button"
                  className="cx-attachment-remove"
                  aria-label={t("calendar.attachments.remove", { name: a.name })}
                  title={t("calendar.attachments.remove", { name: a.name })}
                  onClick={() => remove(a)}
                >
                  <X {...icon("sm")} aria-hidden="true" />
                </button>
              )}
            </li>
          ))}
          {adding.map((name, i) => (
            <li key={`adding-${i}`} className="cx-attachment is-adding" aria-live="polite">
              <span className="cx-attachment-open">
                <FileGlyph kind="FILE" extension={extensionOf(name)} />
                <span className="cx-attachment-name">{name}</span>
                <Spinner small label={t("calendar.attachments.adding", { name })} />
              </span>
            </li>
          ))}
        </ul>
      )}
      {editable && (
        <button type="button" className="cx-attachment-add" onClick={() => void add()}>
          {t("calendar.attachments.add")}
        </button>
      )}
    </section>
  );
}
