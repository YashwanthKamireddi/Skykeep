import { useCallback, useEffect, useMemo, useState } from "react";
import { SignIn, sentence } from "./screens/SignIn";
import { CodeEntry } from "./screens/CodeEntry";
import { Library, type NeedsSignIn } from "./screens/Library";
import { ImportSheet } from "./components/ImportSheet";
import { ConfirmSheet } from "./components/Confirm";
import { StatusLine } from "./components/StatusLine";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { api, messageOf, NEEDS_CODE, NEEDS_SIGNIN, SIGNED_IN } from "./lib/ipc";
import { useI18n } from "./lib/i18n";

type Phase = "checking" | "signin" | "code" | "library";

export default function App() {
  const [phase, setPhase] = useState<Phase>("checking");
  /** How the code screen asks for its code (`CodeEntry`'s `request`). */
  const [codeRequest, setCodeRequest] = useState<"now" | "ask" | undefined>(undefined);
  /**
   * Skykeep signed itself back in and Apple wants a code first. Nothing has been sent: the
   * library stays, with one line saying so, and the code is asked for once the person opens
   * the code screen from it.
   */
  const [codeLapse, setCodeLapse] = useState(false);
  // Why the stored session could not be taken up, said once on the sign-in screen.
  const [why, setWhy] = useState<string | null>(null);
  /** Apple signed the session out while the library was open (see NEEDS_SIGNIN below). */
  /** The password isn't remembered here, by choice: a lapse is expected, not Apple's doing. */
  const [asksPassword, setAsksPassword] = useState(false);
  const [lapsed, setLapsed] = useState(false);
  // The library is still here behind a lapsed session: the sign-in and code screens offer the
  // way back to it. Changes made there stay queued until the session is renewed, as before.
  const kept = lapsed || codeLapse;
  /** A sign-in completed in this window: the one moment Open at Login is asked about. */
  const [signedInHere, setSignedInHere] = useState(false);
  const [askLogin, setAskLogin] = useState(false);
  // The window is shown once the first real screen (the library, or sign-in) is in the page:
  // never the session check before it (see window_ready, lib.rs). Said as soon as React has
  // put it there, not after an animation frame: the window is hidden until then, and a hidden
  // WebKitGTK window draws no frames, so waiting on one left every launch to the three-second
  // fallback. The page is laid out by now and the window paints it as it maps.
  //
  // The library says so itself (`onShown`), once its first screen is drawn with its code in:
  // said as the phase changed, the window mapped onto an empty sidebar and a blank pane.
  const [shown, setShown] = useState(false);
  const show = useCallback(
    (needsYou: boolean) => {
      if (shown) return;
      setShown(true);
      // Started at login, the window stays in the tray unless the person is needed here.
      invoke("window_ready", { needsYou }).catch(() => {});
    },
    [shown],
  );
  useEffect(() => {
    if (phase === "checking" || phase === "library") return;
    show(true);
  }, [phase, show]);
  const libraryShown = useCallback(() => show(false), [show]);

  // On launch, try the stored session before showing anything. This is the whole promise:
  // a returning user should never see the sign-in screen.
  useEffect(() => {
    let cancelled = false;
    // True once it has settled where the window goes; false, or failing, leaves sign-in.
    const launch = async (): Promise<boolean> => {
      const status = await api.status();
      // Always resume rather than trusting stored metadata. Apple's service endpoints
      // authenticate by cookie, and holding a token is not the same as being able to call
      // them — resuming is what establishes the cookies that make the session usable.
      if (status.hasStoredSession && status.libraryReady) {
        // The library is this session's account's already: it opens at once on what it
        // holds, and the session is taken up behind it — a round trip to Apple (seconds on
        // a slow network) is never what stands between a launch and the window. The first
        // refresh waits on it in the engine. Apple wanting a code shows the code screen;
        // a session it will not take back leaves the library readable with the sign-in
        // line over it, as a lapse does.
        const resumed = api.resume();
        setPhase("library");
        // A resume that failed says why (a locked account, say); only Apple declining the
        // session is "signed you out".
        const next = await resumed.catch((err) => {
          if (!cancelled) setWhy(messageOf(err));
          return "signin" as const;
        });
        if (cancelled) return true;
        if (next === "code") setCodeLapse(true);
        else if (next === "signin") setLapsed(true);
        return true;
      }
      if (status.hasStoredSession) {
        // A resume that could not be made says why on the sign-in screen — a keyring that
        // is locked, most often — rather than a bare form that reads as signed out.
        const next = await api.resume().catch((err) => {
          if (!cancelled) setWhy(messageOf(err));
          return "signin" as const;
        });
        if (next === "code") setCodeRequest("ask");
        if (next !== "signin") {
          if (!cancelled) setPhase(next);
          return true;
        }
      }
      return false;
    };
    void launch()
      .catch(() => false)
      .then((settled) => {
        if (!settled && !cancelled) setPhase("signin");
      });
    return () => {
      cancelled = true;
    };
  }, []);

  // A session that lapsed while the window was open, and that Apple will take back only
  // with a code: the code screen, not the sign-in screen — the password is already kept.
  useEffect(() => {
    const stop = listen(NEEDS_CODE, () => setCodeLapse(true));
    return () => {
      void stop.then((unlisten) => unlisten()).catch(() => {});
    };
  }, []);

  // Apple signed the session out: the library stays — still readable — with one line over it
  // saying so, and the sign-in a click away rather than forced in its place. Apple's reason,
  // when it gave one (the account locked, say), is that line (`lapsed`, above).
  useEffect(() => {
    const stop = listen<string | null>(NEEDS_SIGNIN, (e) => {
      if (e.payload) setWhy(messageOf(e.payload));
      setLapsed(true);
    });
    return () => {
      void stop.then((unlisten) => unlisten()).catch(() => {});
    };
  }, []);
  useEffect(() => {
    if (lapsed) api.status().then((s) => setAsksPassword(s.rememberPassword === false), () => {});
  }, [lapsed]);
  // Signed in again, here or in another window: nothing is lapsed any more.
  useEffect(() => {
    const stop = listen(SIGNED_IN, () => {
      setLapsed(false);
      setCodeLapse(false);
      setWhy(null);
    });
    return () => {
      void stop.then((unlisten) => unlisten()).catch(() => {});
    };
  }, []);
  // What the library says while the session is over, and what its Sign In opens. A code is all
  // Apple wants where both were heard: the password was just taken.
  const { t } = useI18n();
  const needsSignIn = useMemo<NeedsSignIn | null>(() => {
    if (codeLapse)
      return {
        message: t("account.signInAgain"),
        run: () => {
          setCodeRequest("now");
          setPhase("code");
        },
      };
    if (lapsed && asksPassword && !why) return { message: t("account.signInAgain"), run: () => setPhase("signin") };
    if (lapsed)
      return {
        message: `${why ? sentence(why) : t("account.appleSignedOut")} ${t("account.localCopyKept")}`,
        ended: true,
        run: () => setPhase("signin"),
      };
    return null;
  }, [codeLapse, lapsed, asksPassword, why, t]);

  // Once, after the first sign-in on this computer: without Open at Login nothing runs after a
  // restart, so reminders don't ring and changes wait until Skykeep is opened. Asked only where
  // the switch would do what it says: Skykeep keeps the entry itself (not the Flatpak), the
  // desktop runs it, and nothing else (Task Manager, a policy) holds it.
  useEffect(() => {
    if (!signedInHere || phase !== "library") return undefined;
    let cancelled = false;
    api.loginItem().then(
      (l) => {
        if (!cancelled && !l.asked && !l.on && l.available !== false && l.honoured && !l.elsewhere) setAskLogin(true);
      },
      () => {},
    );
    return () => {
      cancelled = true;
    };
  }, [signedInHere, phase]);
  const answerLogin = (open: boolean) => {
    setAskLogin(false);
    setSignedInHere(false);
    if (open) void api.loginItemSet(true).catch(() => {});
    void api.loginItemAnswered().catch(() => {});
  };

  // Signed out, the window starts over: nothing of the account is left in its memory either —
  // no picture, no list, no cached answer — for whoever signs in next.
  async function signOut(keep: boolean) {
    await api.signOut(keep);
    window.location.reload();
  }

  // Filling the library is the library's own business now: one refresh covers every
  // service, runs the moment the window opens, and repeats on its own thereafter.


  if (phase === "library")
    return (
      <>
        <Library onSignOut={signOut} onShown={libraryShown} needsSignIn={needsSignIn} />
        <ImportSheet />
        {askLogin && (
          <ConfirmSheet
            title={t("settings.openAtLoginAsk")}
            choices={[{ label: t("settings.openAtLogin"), value: true, primary: true, focus: true }]}
            cancelLabel={t("signin.notNow")}
            onAnswer={() => answerLogin(true)}
            onCancel={() => answerLogin(false)}
          />
        )}
      </>
    );

  return (
    <div className="shell">
      {phase === "checking" && <StatusLine tone="pending">{t("common.checkingSession")}</StatusLine>}
      {phase === "signin" && (
        <SignIn
          onCancel={kept ? () => setPhase("library") : undefined}
          notice={why}
          onResult={(r) => {
            setLapsed(false);
            setCodeLapse(false);
            setCodeRequest(undefined);
            if (r === "complete") setSignedInHere(true);
            setPhase(r === "complete" ? "library" : "code");
          }}
        />
      )}
      {phase === "code" && (
        <CodeEntry
          request={codeRequest}
          onVerified={() => {
            setLapsed(false);
            setCodeLapse(false);
            setSignedInHere(true);
            setPhase("library");
          }}
          onCancel={() => setPhase("signin")}
          onNotNow={kept ? () => setPhase("library") : undefined}
        />
      )}
    </div>
  );
}
