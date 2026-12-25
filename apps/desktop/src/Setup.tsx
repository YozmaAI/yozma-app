import { ArrowLeft, Keyboard, Mic, SendHorizontal } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { SignInButtons, useAuthState } from "./AccountPanel";
import { Art } from "./Art";
import { withKeycap } from "./Keycap";
import { MicDialog } from "./MicDialog";
import { Select } from "./Select";
import { FN_FREE_KEY, ShortcutDialog, useFnBusy } from "./ShortcutDialog";
import { IS_MAC, shortcutLabel } from "./shortcut";
import { AccessNotice, TypingChoice, useSystemAccess } from "./SystemAccess";
import { WindowButtons } from "./WindowButtons";
import {
  type AuthState,
  type LoginCheck,
  type Session,
  type SettingKey,
  type Settings,
  type SystemAccess,
  checkLogin,
  firstTryWaits,
  micLevel,
  micTestStart,
  micTestStop,
  openAgain,
  openLegalPage,
  openMicSettings,
  recentSessions,
  signOut,
} from "./api";
import { LOCALES, LOCALE_NAMES, type Locale, useT } from "./i18n";
import { rememberTyping } from "./later";
import { type SignIn, type Step, firstTry, isSkippable, keepStep, micProblem, setupDoneElsewhere, signInStatus, speechFor, stepsFor, takeKeptStep } from "./setup-flow";

const POLL_MS = 100;
const SESSION_POLL_MS = 500;
const KEY_HELP_AFTER_MS = 8000;
/** The text typed into the field gets there first, wherever it is typed. */
const FILL_AFTER_MS = 400;
/** On Windows a blocked microphone only shows when one is opened: for this long, and again while it is blocked. */
const MIC_LOOK_MS = 1200;
const MIC_LOOK_AGAIN_MS = 2500;
const METER_BARS = 13;

interface SetupProps {
  current: Settings;
  onChoose: (key: SettingKey, value: string) => void;
  /** False when it could not be written down: the setup stays, to try again. */
  onFinish: () => Promise<boolean>;
  /** The account went through the setup on another computer: straight to the Hub. */
  onSkip: () => void;
}

export function Setup({ current, onChoose, onFinish, onSkip }: SetupProps) {
  const t = useT();
  const [problem, setProblem] = useState<string | null>(null);
  const { state, read } = useAuthState(setProblem, t);
  const access = useSystemAccess();
  // `?step=try` opens one step directly when looking at the page in a browser. Never in a build.
  const [kept] = useState(takeKeptStep);
  const [step, setStep] = useState<Step>(() => (import.meta.env.DEV ? (new URLSearchParams(location.search).get("step") as Step | null) : null) ?? kept ?? "signIn");
  const [said, setSaid] = useState<Session | null>(null);
  const [check, setCheck] = useState<LoginCheck | null>(null);
  // The speech language follows the language of the screens until it is chosen by itself.
  const [speechChosen, setSpeechChosen] = useState(false);

  const keptLogin = state?.signedIn;
  const signIn = signInStatus(keptLogin, check);
  const profile = check?.status === "verified" ? check.account : null;
  const typing = access?.typing ?? null;
  const steps = useMemo(() => stepsFor(state?.available ?? true, { mac: IS_MAC, typing }), [state?.available, typing]);
  const index = Math.max(steps.indexOf(step), 0);

  // A build without a backend has no first step to wait on.
  useEffect(() => {
    if (state && step === "signIn" && !steps.includes(step)) setStep("try");
  }, [state, steps, step]);

  const finishing = useRef(false);
  const finish = useCallback(async () => {
    if (finishing.current) return;
    finishing.current = true;
    if (!(await onFinish())) {
      finishing.current = false;
      setProblem(t("problem.save"));
    }
  }, [onFinish, t]);

  // Allowed while the question was on the screen, or before it: nothing is left to ask.
  const typed = step === "typing" && typing === "all";
  useEffect(() => {
    if (!typed) return;
    rememberTyping(true);
    void finish();
  }, [typed, finish]);

  const back = () => {
    setProblem(null);
    setStep(steps[index - 1] ?? steps[0]!);
  };
  const forward = () => {
    setProblem(null);
    const next = steps[index + 1];
    if (next) return setStep(next);
    if (IS_MAC) rememberTyping(typing === "all");
    void finish();
  };

  const verify = useCallback(() => {
    setCheck(null);
    checkLogin()
      .then(setCheck)
      .catch(() => setCheck({ status: "noAnswer" }));
  }, []);

  useEffect(() => {
    if (keptLogin) verify();
    else setCheck(null);
  }, [keptLogin, verify]);

  useEffect(() => {
    if (setupDoneElsewhere(check)) onSkip();
  }, [check, onSkip]);

  // After `Use another account` this is the same moment as a first sign-in.
  const cameBackSignedOut = useRef(false);
  useEffect(() => {
    if (signIn === "signedOut") cameBackSignedOut.current = true;
    if (signIn !== "verified" || !cameBackSignedOut.current) return;
    cameBackSignedOut.current = false;
    // Back from the browser: no reason to make anyone press Continue on a step that is done.
    if (step === "signIn") forward();
    // Only the moment of signing in matters here.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [signIn]);

  const otherAccount = async () => {
    try {
      await signOut();
    } catch {
      setProblem(t("account.signOutProblem"));
    }
    read();
  };

  const chooseLocale = (locale: Locale) => {
    onChoose("locale", locale);
    if (!speechChosen) onChoose("language_hints", speechFor(locale));
  };

  const nav = (
    <>
      {index > 0 && (
        <button type="button" className="setup-back" data-action="back" onClick={back}>
          <ArrowLeft size={13} strokeWidth={1.6} />
          {t("setup.back")}
        </button>
      )}
      {isSkippable(step) && step !== "typing" && !said && (
        <button type="button" className="setup-skip" data-action="skip" onClick={forward}>
          {t("setup.skip")}
        </button>
      )}
    </>
  );

  return (
    <main className="setup" data-step={step}>
      <header className="setup-top" data-tauri-drag-region>
        <div className="intro-dots setup-dots" aria-hidden="true" data-tauri-drag-region>
          {steps.map((name, position) => (
            <i key={name} className={position <= index ? "on" : ""} />
          ))}
        </div>
        <Select className="setup-locale" aria-label={t("settings.locale")} value={current.locale} onChange={(event) => chooseLocale(event.target.value as Locale)}>
          {LOCALES.map((locale) => (
            <option key={locale} value={locale}>
              {LOCALE_NAMES[locale]}
            </option>
          ))}
        </Select>
        <div className="setup-window">
          <WindowButtons />
        </div>
      </header>

      {problem && (
        <p className="problem setup-problem" role="alert">
          {problem}
        </p>
      )}

      <AccessNotice only="misplaced" />

      {step === "signIn" && (
        <SignInStep
          signIn={signIn}
          name={profile?.displayName ?? profile?.email ?? t("account.fallbackName")}
          email={profile?.displayName ? profile.email : null}
          loginProblem={state?.loginProblem ?? null}
          next={
            <button type="button" className="btn solid big" data-action="next" onClick={forward}>
              {t("setup.next")}
            </button>
          }
          onRetry={verify}
          onOtherAccount={() => void otherAccount()}
        />
      )}
      {step === "try" && (
        <TryStep
          nav={nav}
          current={current}
          onChoose={(key, value) => {
            if (key === "language_hints") setSpeechChosen(true);
            onChoose(key, value);
          }}
          mic={access?.mic ?? null}
          said={said}
          onSaid={setSaid}
          isLast={index === steps.length - 1}
          onNext={forward}
        />
      )}
      {step === "typing" && access && (
        <div className="setup-body ribbons">
          <div className="center-screen">
            {nav}
            <TypingChoice
              access={access}
              onCopy={forward}
              onOpenAgain={() => {
                keepStep("typing");
                void openAgain();
              }}
            />
          </div>
        </div>
      )}
    </main>
  );
}

interface SignInStepProps {
  signIn: SignIn;
  name: string;
  email: string | null;
  loginProblem: AuthState["loginProblem"];
  next: React.ReactNode;
  onRetry: () => void;
  onOtherAccount: () => void;
}

function SignInStep({ signIn, name, email, loginProblem, next, onRetry, onOtherAccount }: SignInStepProps) {
  const t = useT();
  const signedIn = signIn === "verified" || signIn === "restricted";
  return (
    <div className="setup-body split">
      <div className="split-left center">
        <div className="wordmark">
          <Art name="logo.png" />
          Yozma
        </div>
        <h1>{t("setup.signInTitle")}</h1>
        <p className="lead">{t("setup.signInBody")}</p>
        {signIn === "checking" && (
          <p className="status muted" role="status">
            {t("setup.signInChecking")}
          </p>
        )}
        {signIn === "signedOut" && (
          <>
            <SignInButtons loginProblem={loginProblem} />
            <p className="sign-note muted">
              {t("setup.signInTerms")}{" "}
              <button type="button" className="btn link" onClick={() => void openLegalPage("terms")}>
                {t("setup.readTerms")}
              </button>
              {" · "}
              <button type="button" className="btn link" onClick={() => void openLegalPage("privacy")}>
                {t("setup.readPrivacy")}
              </button>
            </p>
          </>
        )}
        {signedIn && (
          <>
            <div className="signed-card" role="status">
              <div className="who">
                <p>{t("setup.signedInAs")}</p>
                <h3>{name}</h3>
                {email && <p>{email}</p>}
              </div>
            </div>
            {signIn === "restricted" && (
              <p className="problem signed-note" role="alert">
                {t("account.restricted")}
              </p>
            )}
            <div className="signed-actions">
              {signIn === "verified" && next}
              <button type="button" className="btn big" onClick={onOtherAccount}>
                {t("setup.otherAccount")}
              </button>
            </div>
          </>
        )}
        {signIn === "noAnswer" && (
          <div className="problem signed-note" role="alert">
            <p>{t("account.readProblem")}</p>
            <button type="button" className="btn" onClick={onRetry}>
              {t("setup.retry")}
            </button>
          </div>
        )}
      </div>
      <div className="split-right hero">
        <Art name="logo.png" />
      </div>
    </div>
  );
}

/** Pale pills at rest. With sound they light up from the middle out, as a voice would. */
function Bars({ level }: { level: number }) {
  const middle = (METER_BARS - 1) / 2;
  return (
    <div className="bars" aria-hidden="true">
      {Array.from({ length: METER_BARS }, (_, index) => {
        const closeness = 1 - Math.abs(index - middle) / (middle + 1);
        const reach = Math.min(level * 1.6, 1);
        const on = reach > 0.05 && closeness >= 1 - reach;
        return <i key={index} className={on ? "on" : undefined} style={on ? { transform: `scaleY(${0.55 + 0.45 * closeness * reach})` } : undefined} />;
      })}
    </div>
  );
}

/** Why Windows keeps the microphone from Yozma, found by opening it for a moment. Nothing is kept of it. */
function useMicLook(active: boolean): { failure: string | null; looking: boolean } {
  const [failure, setFailure] = useState<string | null>(null);
  const [looking, setLooking] = useState(false);
  useEffect(() => {
    if (!active) return;
    let timer: ReturnType<typeof setTimeout>;
    let live = true;
    const look = () => {
      setLooking(true);
      void micTestStart().catch(() => undefined);
      timer = setTimeout(() => {
        void micLevel()
          .then((reading) => {
            void micTestStop().catch(() => undefined);
            if (!live) return;
            setLooking(false);
            setFailure(reading.failure);
            if (reading.failure) timer = setTimeout(look, MIC_LOOK_AGAIN_MS);
          })
          .catch(() => undefined);
      }, MIC_LOOK_MS);
    };
    look();
    return () => {
      live = false;
      clearTimeout(timer);
      setLooking(false);
      void micTestStop().catch(() => undefined);
    };
  }, [active]);
  return { failure, looking };
}

interface TryStepProps {
  nav: React.ReactNode;
  current: Settings;
  onChoose: (key: SettingKey, value: string) => void;
  /** Null where nobody asks, as on Windows. */
  mic: SystemAccess["mic"] | null;
  said: Session | null;
  onSaid: (session: Session | null) => void;
  isLast: boolean;
  onNext: () => void;
}

/**
 * The first sentence, said into Yozma's own field: a real dictation, which proves the microphone and
 * the key at once and needs no other permission.
 */
function TryStep({ nav, current, onChoose, mic, said, onSaid, isLast, onNext }: TryStepProps) {
  const t = useT();
  const [text, setText] = useState(said?.text ?? "");
  const [level, setLevel] = useState(0);
  const [heard, setHeard] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const [waited, setWaited] = useState(false);
  const [dialog, setDialog] = useState<"mic" | "key" | null>(null);
  const since = useRef(Date.now());
  const field = useRef<HTMLTextAreaElement>(null);
  const label = shortcutLabel(current.hotkey);
  const fnBusy = useFnBusy(current.hotkey);

  useEffect(() => {
    void firstTryWaits(true).catch(() => undefined);
    return () => void firstTryWaits(false).catch(() => undefined);
  }, []);

  // macOS asks as the page opens: in the middle of the first press its question would cut it short.
  const asking = mic === "not_asked";
  useEffect(() => {
    if (!asking) return;
    void micTestStart().catch(() => undefined);
    return () => void micTestStop().catch(() => undefined);
  }, [asking]);
  const { failure: looked, looking } = useMicLook(!IS_MAC && dialog === null && said === null);

  useEffect(() => {
    // What the look at the microphone hears is the room, not a dictation.
    if (said || dialog !== null || looking) return;
    const levels = setInterval(() => {
      void micLevel().then((reading) => {
        setLevel(reading.level);
        if (reading.level > 0) setHeard(true);
      }, () => undefined);
    }, POLL_MS);
    const results = setInterval(() => {
      void recentSessions().then((sessions) => {
        const now = firstTry(sessions, since.current);
        setFailure(now.failure);
        if (now.said) onSaid(now.said);
      }, () => undefined);
    }, SESSION_POLL_MS);
    return () => {
      clearInterval(levels);
      clearInterval(results);
      setLevel(0);
    };
  }, [said, dialog, looking, onSaid]);

  // Where typing is not allowed the text comes through the history and not into the field.
  useEffect(() => {
    if (!said?.text) return;
    const words = said.text;
    const timer = setTimeout(() => setText((now) => (now === "" ? words : now)), FILL_AFTER_MS);
    return () => clearTimeout(timer);
  }, [said]);

  const problem = mic === "blocked" ? "denied" : micProblem(looked ?? (failure?.startsWith("MIC_") ? failure : null));

  useEffect(() => {
    if (heard || asking || problem || dialog !== null) return;
    const timer = setTimeout(() => setWaited(true), KEY_HELP_AFTER_MS);
    return () => {
      clearTimeout(timer);
      setWaited(false);
    };
  }, [heard, asking, problem, dialog, current.hotkey]);

  const again = () => {
    since.current = Date.now();
    setText("");
    setFailure(null);
    onSaid(null);
    field.current?.focus();
  };

  return (
    <div className="setup-body ribbons">
      <div className="center-screen try-screen">
        {nav}
        <h1>{said ? t("try.saidTitle") : withKeycap(t("try.title"), "plain", label)}</h1>
        <p className="lead">{t(said ? "try.saidLead" : "try.lead")}</p>
        {/* An ordinary field in an ordinary window: this is a real dictation, not a pretend one. */}
        <section className="app-card" onClick={() => field.current?.focus()}>
          <div className="app-card-head">Telegram</div>
          <div className="app-card-body">
            <div className="chat-line">
              <span className="avatar">
                <Art name="avatar-aziza.png" />
              </span>
              <p>
                <b>{t("setup.practiceFrom")}</b>
                {t("setup.practiceAsk")}
              </p>
            </div>
            <div className="chat-field">
              <textarea ref={field} aria-label={t("setup.practicePlaceholder")} placeholder=" " autoFocus value={text} onChange={(event) => setText(event.target.value)} />
              <SendHorizontal className="chat-send" size={14} strokeWidth={1.6} />
            </div>
          </div>
        </section>

        {said ? (
          <div className="try-actions">
            <button type="button" className="btn solid big" data-action="next" onClick={onNext}>
              {t(isLast ? "try.open" : "setup.next")}
            </button>
            <button type="button" className="btn link" onClick={again}>
              {t("try.again")}
            </button>
          </div>
        ) : problem ? (
          <div className="problem try-problem" role="alert">
            <p>{t(problem === "missing" ? "setup.micMissing" : problem === "busy" ? "setup.micBusy" : IS_MAC ? "mac.micBlocked" : "setup.micDenied")}</p>
            <div className="try-problem-actions">
              {(problem === "denied" || problem === "other") && (
                <button type="button" className="btn" onClick={() => void openMicSettings()}>
                  {t("setup.micOpenSettings")}
                </button>
              )}
              <button type="button" className="btn link" onClick={onNext}>
                {t("mac.later")}
              </button>
            </div>
          </div>
        ) : (
          <>
            <div className="try-hold">
              <span className={level > 0 ? "big-key lit" : "big-key"}>{label}</span>
              <Bars level={level} />
            </div>
            <p className="under-card" role="status">
              {asking ? t("mac.micAsking") : failure ? t("setup.practiceFailed") : waited ? t(IS_MAC ? "mac.keyHelp" : "setup.keyHelp") : " "}
            </p>
            {fnBusy && !asking && (
              <p className="try-fn">
                {t("try.fnBusy")}{" "}
                <button type="button" className="btn link" onClick={() => onChoose("hotkey", FN_FREE_KEY)}>
                  {t("try.fnSwitch")}
                </button>
              </p>
            )}
            <div className="try-chips">
              <Select aria-label={t("settings.speech")} value={current.language_hints} onChange={(event) => onChoose("language_hints", event.target.value)}>
                <option value="uz-UZ,en-US">{t("settings.speechUzbek")}</option>
                <option value="ru-RU,en-US">{t("settings.speechRussian")}</option>
              </Select>
              <button type="button" className="chip" onClick={() => setDialog("mic")}>
                <Mic size={13} strokeWidth={1.6} />
                {t("settings.microphone")}
              </button>
              <button type="button" className="chip" onClick={() => setDialog("key")}>
                <Keyboard size={13} strokeWidth={1.6} />
                {t("setup.keyEdit")}
              </button>
            </div>
          </>
        )}
      </div>
      {dialog === "mic" && <MicDialog current={current} onChoose={onChoose} onClose={() => setDialog(null)} />}
      {dialog === "key" && <ShortcutDialog current={current} onChoose={onChoose} onClose={() => setDialog(null)} />}
    </div>
  );
}
