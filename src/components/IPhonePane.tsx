/**
 * Settings › iPhone: the iPhone's notifications on this computer, over Bluetooth, with nothing
 * installed on the iPhone (src-tauri/src/phone.rs, crates/quince-phone). One switch, then the
 * iPhone itself as System Settings' Bluetooth pane shows a device: its name, its battery, and a
 * line that says only what is true — "Notifications arriving" only when they are, never just
 * because Bluetooth is linked — and, for every other state, what to do about it. Under it, copy
 * and paste with the iPhone, which goes through iCloud and needs no Bluetooth
 * (src-tauri/src/phone_clipboard.rs).
 */
import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { BatteryMedium, Smartphone } from "lucide-react";
import { messageOf, phoneApi, type PhoneApp, type PhoneView } from "../lib/ipc";
import { useI18n, type Key } from "../lib/i18n";
import { toast } from "./Toast";
import { copyText } from "../lib/clipboard";
import { onWindows } from "../lib/platform";
import { useConfirm } from "./Confirm";

export function IPhonePane() {
  const { t } = useI18n();
  const [view, setView] = useState<PhoneView | null>(null);
  const [busy, setBusy] = useState(false);
  const [apps, setApps] = useState<PhoneApp[]>([]);
  const [confirm, confirmSheet] = useConfirm();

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
  const toggleClipboard = async () => {
    setBusy(true);
    try {
      setView(await phoneApi.setClipboard(!view.clipboard));
    } catch (e) {
      toast({ message: messageOf(e), tone: "error" });
    }
    setBusy(false);
  };
  const toggleInbox = async () => {
    setBusy(true);
    try {
      setView(await phoneApi.setInbox(!view.inbox));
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
  // As Bluetooth settings forget a device: asked first, since pairing again takes the iPhone in hand.
  const forget = async () => {
    const name = view.name ?? "iPhone";
    const yes = await confirm({
      title: t("phone.forgetTitle", { name }),
      body: t("phone.forgetBody"),
      action: t("phone.forgetAction"),
      danger: true,
    });
    if (yes) await phoneApi.forget().catch((e) => toast({ message: messageOf(e), tone: "error" }));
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
  // Windows pairs in its own Bluetooth settings (opened by Pair), not by this computer finding the iPhone.
  const line = status === "pairing" && onWindows ? t("phone.status.pairingWindows") : status ? t(`phone.status.${status}` as Key) : "";

  return (
    <>
      <p className="phone-intro">{t("phone.subtitle")}</p>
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
                  <Smartphone size={18} strokeWidth={1.75} />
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
                    <BatteryMedium
                      size={15}
                      strokeWidth={1.75}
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
              {paired && (
                <div className="settings-row phone-forget">
                  <button className="quiet is-danger" onClick={() => void forget()}>
                    {t("phone.forget")}
                  </button>
                </div>
              )}
            </div>
            {status === "noBluetooth" && !view.snap && (
              <div className="connect-actions">
                <button className="quiet" onClick={() => void phoneApi.bluetoothOn().catch(() => {})}>
                  {t("phone.bluetoothOn")}
                </button>
              </div>
            )}
            {/* Replies go over a second permission on the iPhone (Message Access): said once here,
                where the person looks, not only when a reply is refused. Linux only for now. */}
            {paired && !onWindows && (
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
              </div>
            )}
          </section>
        )}
        {view.enabled && (
          <section className="phone-apps" aria-label={t("phone.apps.title")}>
            <span className="settings-hint">{t("phone.apps.title")}</span>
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
                        <Smartphone size={13} strokeWidth={1.75} />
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
                <span className="settings-hint">{t("phone.previewsHint")}</span>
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
        <div className="settings-group">
          <div className="settings-row">
            <span className="settings-label settings-stack">
              {t("phone.clipboard.title")}
              <span className="settings-hint">{t("phone.clipboard.hint")}</span>
            </span>
            <button
              className="switch"
              role="switch"
              aria-checked={view.clipboard}
              aria-label={t("phone.clipboard.title")}
              disabled={busy}
              onClick={() => void toggleClipboard()}
            >
              <span className="switch-knob" />
            </button>
          </div>
        </div>
        {view.clipboard && (
          <section className="phone-steps" aria-label={t("phone.clipboard.setup")}>
            <span className="settings-hint">{t("phone.clipboard.setup")}</span>
            <ol>
              <li>{t("phone.clipboard.stepCopy")}</li>
              <li>{t("phone.clipboard.stepPaste")}</li>
              <li>{t("phone.clipboard.stepBackTap")}</li>
            </ol>
            {!view.clipboardSends && (
              <span className="settings-hint">{t("phone.clipboard.receiveOnly")}</span>
            )}
          </section>
        )}
        <div className="settings-group">
          <div className="settings-row">
            <span className="settings-label settings-stack">
              {t("phone.inbox.title")}
              <span className="settings-hint">{t("phone.inbox.hint")}</span>
            </span>
            <button
              className="switch"
              role="switch"
              aria-checked={view.inbox}
              aria-label={t("phone.inbox.title")}
              disabled={busy}
              onClick={() => void toggleInbox()}
            >
              <span className="switch-knob" />
            </button>
          </div>
        </div>
        {view.inbox && (
          <section className="phone-steps" aria-label={t("phone.inbox.title")}>
            <ol>
              <li>{t("phone.inbox.stepSave", { folder: view.inboxFolder })}</li>
              <li>{t("phone.inbox.stepArrive")}</li>
            </ol>
          </section>
        )}
      </div>
      {confirmSheet}
    </>
  );
}
