/**
 * Settings › iPhone: the iPhone's notifications on this computer, over Bluetooth, with nothing
 * installed on the iPhone (src-tauri/src/phone.rs, crates/quince-phone). One switch, then the
 * iPhone itself as System Settings' Bluetooth pane shows a device: its name, its battery, and a
 * line that says only what is true — "Notifications arriving" only when they are, never just
 * because Bluetooth is linked — and, for every other state, what to do about it.
 */
import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { BatteryMedium, Smartphone } from "lucide-react";
import { icon } from "./icon";
import { messageOf, phoneApi, type PhoneApp, type PhoneView } from "../lib/ipc";
import { useI18n, type Key } from "../lib/i18n";
import { toast } from "./Toast";
import { copyText } from "../lib/clipboard";

export function IPhonePane() {
  const { t } = useI18n();
  const [view, setView] = useState<PhoneView | null>(null);
  const [busy, setBusy] = useState(false);
  const [apps, setApps] = useState<PhoneApp[]>([]);

  useEffect(() => {
    let live = true;
    void phoneApi.view().then(
      (v) => live && setView(v),
      () => {},
    );
    const off = listen<PhoneView>(
      "quince://phone",
      (e) => live && setView(e.payload),
    );
    // A new iPhone app's first notification lists it.
    const loadApps = () =>
      void phoneApi.apps().then(
        (a) => live && setApps(a),
        () => {},
      );
    loadApps();
    const offApps = listen("quince://phone-apps", loadApps);
    return () => {
      live = false;
      void off.then((f) => f());
      void offApps.then((f) => f());
    };
  }, []);

  if (!view) return null;
  if (!view.supported) {
    return (
      <div className="settings-group">
        <div className="settings-row">
          <span className="settings-label settings-hint">
            {t("phone.unsupported")}
          </span>
        </div>
      </div>
    );
  }

  const toggle = async () => {
    setBusy(true);
    try {
      setView(await phoneApi.setEnabled(!view.enabled));
    } catch (e) {
      toast({ message: messageOf(e), tone: "error" });
    }
    setBusy(false);
  };
  const togglePreviews = async () => {
    try {
      setView(await phoneApi.setPreviews(!view.previews));
    } catch (e) {
      toast({ message: messageOf(e), tone: "error" });
    }
  };
  const paired = ["away", "connecting", "needsSharing", "live", "recovering"].includes(view.status);
  const allowApp = async (a: PhoneApp) => {
    try {
      setApps(await phoneApi.setAppAllowed(a.id, !a.allowed));
    } catch (e) {
      toast({ message: messageOf(e), tone: "error" });
    }
  };
  const status = view.status;
  const line = status ? t(`phone.status.${status}` as Key) : "";

  return (
    <>
      {/* One column, as System Settings' Bluetooth pane: the switch, then the device under it. */}
      <div className="phone-column">
        <div className="settings-group">
          <div className="settings-row">
            <span className="settings-label">{t("phone.show")}</span>
            <button
              className="switch"
              role="switch"
              aria-checked={view.enabled}
              aria-label={t("phone.show")}
              disabled={busy}
              onClick={() => void toggle()}
            >
              <span className="switch-knob" />
            </button>
          </div>
        </div>
        {view.enabled && (
          <section className="phone-device" aria-live="polite">
            <div className="settings-group">
              <div className="settings-row phone-row">
                <span className="phone-tile" aria-hidden="true">
                  <Smartphone {...icon("lg")} />
                </span>
                <span className="settings-label settings-stack">
                  <span>{view.name ?? "iPhone"}</span>
                  <span
                    className={`settings-hint phone-status is-${status || "away"}`}
                  >
                    {status === "live" && (
                      <span className="phone-dot" aria-hidden="true" />
                    )}
                    {line}
                  </span>
                </span>
                {view.battery !== null && status === "live" && (
                  <span className="phone-battery">
                    <BatteryMedium {...icon("md")} 
                     
                     
                      aria-hidden="true"
                    />
                    {view.battery}%
                  </span>
                )}
              </div>
              {status === "pairing" && view.code && (
                <div className="settings-row phone-code-row">
                  <span className="phone-code" aria-label={view.code}>
                    {view.code.slice(0, 3)} {view.code.slice(3)}
                  </span>
                  <span className="settings-hint">
                    {t("phone.code", { code: view.code })}
                  </span>
                </div>
              )}
            </div>
            {/* Replies go over a second permission on the iPhone (Message Access): said once here,
                where the person looks, not only when a reply is refused. */}
            {paired && (
              <p className="settings-hint phone-note">{t("phone.replyHint")}</p>
            )}
            {status === "noBluetooth" && view.snap && (
            <div className="phone-snap">
              <span className="settings-hint">{t("phone.snapConnect")}</span>
              <code className="phone-command">snap connect skykeep:bluez</code>
              <button
                className="quiet"
                onClick={() => void copyText("snap connect skykeep:bluez").then((done) => done && toast({ message: t("connections.addSheet.copied"), tone: "done" }))}
              >
                {t("connections.addSheet.copy")}
              </button>
            </div>
          )}
          {(status === "notPaired" || status === "pairing") && (
              <div className="connect-actions">
                {status === "notPaired" ? (
                  <button
                    className="quiet"
                    onClick={() => void phoneApi.pair()}
                  >
                    {t("phone.pair")}
                  </button>
                ) : (
                  <button
                    className="quiet"
                    onClick={() => void phoneApi.cancelPair()}
                  >
                    {t("phone.cancel")}
                  </button>
                )}
                {status === "pairing" && view.code && (
                  <button className="primary" onClick={() => void phoneApi.confirmPair()}>
                    {t("phone.confirm")}
                  </button>
                )}
              </div>
            )}
          </section>
        )}
        {view.enabled && (
          <section className="phone-apps" aria-label={t("phone.apps.title")}>
            <h3 className="settings-heading">{t("phone.apps.title")}</h3>
            <div className="settings-group">
              {apps.length === 0 ? (
                <div className="settings-row">
                  <span className="settings-label settings-hint">
                    {status === "live" ? t("phone.apps.try") : t("phone.apps.none")}
                  </span>
                </div>
              ) : (
                apps.map((a) => (
                  <div className="settings-row phone-app" key={a.id}>
                    {a.icon ? (
                      <img className="phone-app-icon" src={a.icon} alt="" />
                    ) : (
                      <span className="phone-app-icon is-blank" aria-hidden="true">
                        <Smartphone {...icon("sm")} />
                      </span>
                    )}
                    <span className="settings-label">{a.name}</span>
                    <button
                      className="switch"
                      role="switch"
                      aria-checked={a.allowed}
                      aria-label={a.name}
                      onClick={() => void allowApp(a)}
                    >
                      <span className="switch-knob" />
                    </button>
                  </div>
                ))
              )}
            </div>
          </section>
        )}
        {view.enabled && (
          <div className="settings-group">
            <div className="settings-row">
              <span className="settings-label settings-stack">
                {t("phone.previews")}
              </span>
              <button
                className="switch"
                role="switch"
                aria-checked={view.previews}
                aria-label={t("phone.previews")}
                onClick={() => void togglePreviews()}
              >
                <span className="switch-knob" />
              </button>
            </div>
          </div>
        )}
      </div>
    </>
  );
}
