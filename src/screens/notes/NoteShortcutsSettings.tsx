import { invoke } from "@tauri-apps/api/core";
import { onWindows } from "../../lib/platform";
import { useState } from "react";
import { useI18n } from "../../lib/i18n";
import { NOTE_ACTIONS, NOTE_SHORTCUTS, noteBinding, noteChord, readNoteBindings,
  saveNoteBindings, unavailableChord, type NoteAction } from "./noteShortcuts";

export function NoteShortcutsSettings() {
  const { t } = useI18n();
  const [bindings, setBindings] = useState(readNoteBindings);
  const [recording, setRecording] = useState<NoteAction | null>(null);
  const [error, setError] = useState(false);

  const [saving, setSaving] = useState(false);
  async function save(next: typeof bindings) {
    if (saving) return;
    if (onWindows && next.newNote !== bindings.newNote) {
      setSaving(true);
      try {
        await invoke("set_note_hotkey", { chord: next.newNote === "Ctrl+N" ? "" : next.newNote || "" });
      } catch {
        setError(true);
        return;
      } finally {
        setSaving(false);
      }
    }
    saveNoteBindings(next);
    setBindings(next);
    setRecording(null);
    setError(false);
  }

  return (
    <>
      <h2 className="settings-heading">{t("sidebar.notes")}</h2>
      <div className="settings-group">
        {NOTE_ACTIONS.map((action) => {
          const label = t(NOTE_SHORTCUTS[action][0]);
          const binding = noteBinding(action, bindings);
          const active = recording === action;
          return (
            <div className="settings-row" key={action}>
              <span>{label}</span>
              <button
                type="button"
                className="quiet"
                aria-label={`${label} · ${t("settings.shortcutChange")}`}
                aria-pressed={active}
                onClick={() => { setRecording(action); setError(false); }}
                onBlur={() => { setRecording(null); setError(false); }}
                onKeyDown={(event) => {
                  if (!active || saving || event.key === "Tab") return;
                  const chord = noteChord(event.nativeEvent);
                  event.preventDefault();
                  event.stopPropagation();
                  if (event.key === "Escape") {
                    setRecording(null);
                    setError(false);
                  } else if (!event.ctrlKey && !event.metaKey && (event.key === "Backspace" || event.key === "Delete")) {
                    save({ ...bindings, [action]: "" });
                  } else if (chord) {
                    if (unavailableChord(chord, action, bindings)) setError(true);
                    else save({ ...bindings, [action]: chord });
                  }
                }}
              >
                {active ? t("settings.shortcutCapture") : binding || t("common.none")}
              </button>
              {active && error && <span role="alert">{t("settings.shortcutConflict")}</span>}
            </div>
          );
        })}
        <div className="settings-row">
          <button type="button" className="quiet" onClick={() => save({})}>{t("settings.shortcutReset")}</button>
        </div>
      </div>
    </>
  );
}
