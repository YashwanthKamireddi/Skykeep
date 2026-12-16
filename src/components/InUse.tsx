import { useI18n, type Words } from "../lib/i18n";
import { useInUse } from "../lib/inUse";

/** "Notes and Reminders", in the reader's language; Skykeep's own status read as Skykeep. */
export function servicesSaid({ appName, lang }: Words, services: string[]): string {
  const names = services.map((s) => appName(s) ?? "Skykeep");
  return new Intl.ListFormat(lang, { type: "conjunction" }).format([...new Set(names)]);
}

/**
 * The line at the foot of a sidebar while an app connected through Skykeep is at work — "Claude
 * is using Notes" — so the person sees the access while it happens, as a phone's dot shows a
 * microphone in use. A green dot and the words, never the colour alone; it goes 30 seconds after
 * the app's last request. Pressed, it opens Settings › Connections on Activity.
 */
export function InUse({ onOpen }: { onOpen: () => void }) {
  const words = useI18n();
  const { t, plural, lang } = words;
  const apps = useInUse();
  if (apps.length === 0) return null;
  const services = servicesSaid(words, apps.flatMap((a) => a.services));
  const names = new Intl.ListFormat(lang, { type: "conjunction" }).format(apps.map((a) => a.name));
  const line = t(`connections.inUse${plural(apps.length)}`, { names, services });
  return (
    <button className="in-use" onClick={onOpen} title={t("connections.inUseOpen")}>
      <span className="in-use-dot" aria-hidden="true" />
      <span className="in-use-text" role="status">
        {line}
      </span>
    </button>
  );
}
