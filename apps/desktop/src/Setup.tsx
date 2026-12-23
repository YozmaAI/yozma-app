import { ArrowLeft, ArrowRight, Check, ChevronRight, Pencil, RotateCcw, SendHorizontal, X } from "lucide-react";
import { Fragment, useCallback, useContext, useEffect, useMemo, useRef, useState } from "react";
import { SignInButtons, useAuthState } from "./AccountPanel";
import { Art } from "./Art";
import { withEmphasis, withKeycap } from "./Keycap";
import { MicDialog } from "./MicDialog";
import { Select } from "./Select";
import { FnHint, ShortcutDialog } from "./ShortcutDialog";
import { IS_MAC } from "./shortcut";
import { AccessNotice, TypingAccess, useSystemAccess } from "./SystemAccess";
import { WindowButtons } from "./WindowButtons";
import {
  type AuthState,
  type LoginCheck,
  type Session,
  type SettingKey,
  type Settings,
  checkLogin,
  keyState,
  keyTestStart,
  keyTestStop,
  micLevel,
  micTestStart,
  micTestStop,
  openMicSettings,
  recentSessions,
  signOut,
  openLegalPage,
  recordSurvey,
  setVoiceDonation,
} from "./api";
import { formatDecimal, formatNumber, wordsPerMinute } from "./format";
import { LOCALES, LOCALE_NAMES, LocaleContext, type MessageKey, useT } from "./i18n";
import { VOICE_CONSENT_VERSION } from "../../../packages/shared/src/plans";
import { shortcutLabel } from "./shortcut";
import {
  HEARD_LEVEL,
  SPEECH_LANGUAGES,
  SPEECH_MODEL_MB,
  STAGES,
  type SignIn,
  type SpeechLanguage,
  type Step,
  TYPICAL_SPEAKING_RATE,
  TYPICAL_TYPING_RATE,
  canLeave,
  correctLength,
  hintsFor,
  hoursSaved,
  isSkippable,
  languagesOf,
  micProblem,
  needsProof,
  progressOf,
  setupDoneElsewhere,
  signInStatus,
  stageState,
  stepsFor,
  takeKeptStep,
  timesFaster,
  toggleLanguage,
  typingRate,
} from "./setup-flow";

const POLL_MS = 100;
const SESSION_POLL_MS = 500;
const KEY_FLASH_MS = 300;
/** Long enough to see the key light up and read that it worked. */
const KEY_STEP_LINGER_MS = 900;
const KEY_HELP_AFTER_MS = 8000;
const TYPING_TEST_SECONDS = 30;
const METER_BARS = 13;

interface SetupProps {
  current: Settings;
  onChoose: (key: SettingKey, value: string) => void;
  onFinish: () => void;
  /** The account went through the setup on another computer: straight to the Hub. */
  onSkip: () => void;
}

export function Setup({ current, onChoose, onFinish, onSkip }: SetupProps) {
  const t = useT();
  const [problem, setProblem] = useState<string | null>(null);
  const { state, read } = useAuthState(setProblem, t);
  // `?step=key` opens one step directly when looking at the page in a browser. Never in a build.
  const [kept] = useState(takeKeptStep);
  const [step, setStep] = useState<Step>(() => (import.meta.env.DEV ? (new URLSearchParams(location.search).get("step") as Step | null) : null) ?? kept ?? "signIn");
  const [micHeard, setMicHeard] = useState(false);
  const [keyPressed, setKeyPressed] = useState(false);
  const [practice, setPractice] = useState<Session | null>(null);
  const [handsFree, setHandsFree] = useState<Session | null>(null);
  const [check, setCheck] = useState<LoginCheck | null>(null);
  // Measured on the typing race, if anyone runs it.
  const [typedRate, setTyping] = useState<number | null>(null);
  const typing = typedRate ?? TYPICAL_TYPING_RATE;

  const keptLogin = state?.signedIn;
  const signIn = signInStatus(keptLogin, check);
  const profile = check?.status === "verified" ? check.account : null;
  // Asked once here only while the server collects voices; the answer is kept, so it is not asked again.
  const askVoice = profile?.voiceDonationEnabled === true && current.voice_donation !== "on";
  const steps = useMemo(() => stepsFor(state?.available ?? true, askVoice || step === "voice"), [state?.available, askVoice, step]);
  const index = Math.max(steps.indexOf(step), 0);

  // A build without a backend has no first step to wait on.
  useEffect(() => {
    if (state && !steps.includes(step)) setStep(steps[0] ?? "mic");
  }, [state, steps, step]);

  const heard = useCallback(() => setMicHeard(true), []);
  const pressed = useCallback(() => setKeyPressed(true), []);

  const go = (delta: number) => {
    setProblem(null);
    setStep(steps[Math.min(Math.max(index + delta, 0), steps.length - 1)] ?? "mic");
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
    if (step === "signIn") go(1);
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

  // The press has answered: with the key let go, on to the next thing to learn.
  const keyLetGo = useCallback(() => setStep((now) => (now === "key" ? "practice" : now)), []);

  const proofs: Partial<Record<Step, boolean>> = { mic: micHeard, key: keyPressed, practice: practice !== null, handsFree: handsFree !== null };
  const ready = canLeave(step, { signIn }) && (!needsProof(step) || proofs[step] === true);
  const dark = step === "result" || step === "savings";
  const next = (label = t("setup.next")) => (
    <button type="button" className="btn solid big" data-action="next" disabled={!ready} onClick={() => go(1)}>
      {label}
    </button>
  );
  const nav = (
    <>
      {index > 0 && (
        <button type="button" className="setup-back" data-action="back" onClick={() => go(-1)}>
          <ArrowLeft size={13} strokeWidth={1.6} />
          {t("setup.back")}
        </button>
      )}
      {isSkippable(step) && (
        <button type="button" className="setup-skip" data-action="skip" onClick={() => go(1)}>
          {t("setup.skip")}
        </button>
      )}
    </>
  );

  // The result needs someone's real voice, or the plan's measure of it.
  const measured = practice ? wordsPerMinute(practice.wordCount, practice.durationMs) : null;

  return (
    <main className={dark ? "setup dark" : "setup"} data-step={step}>
      <header className="setup-top" data-tauri-drag-region>
        <ol className="setup-steps" aria-hidden="true" data-tauri-drag-region>
          {STAGES.filter((stage) => stage.steps.some((name) => steps.includes(name))).map((stage, position) => (
            <Fragment key={stage.label}>
              {position > 0 && <ChevronRight size={14} strokeWidth={stageState(stage, step, steps) === "later" ? 1.4 : 2} className={stageState(stage, step, steps)} />}
              <li className={stageState(stage, step, steps)}>{t(stage.label)}</li>
            </Fragment>
          ))}
        </ol>
        <Select className="setup-locale" aria-label={t("settings.locale")} value={current.locale} onChange={(event) => onChoose("locale", event.target.value)}>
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
      <div className="setup-progress" aria-hidden="true">
        <div style={{ width: `${progressOf(step, steps)}%` }} />
      </div>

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
          next={next()}
          onRetry={verify}
          onOtherAccount={() => void otherAccount()}
        />
      )}
      {step === "about" && <AboutStep nav={nav} onDone={() => go(1)} />}
      {step === "languages" && <LanguagesStep nav={nav} current={current} onChoose={onChoose} onNext={() => go(1)} />}
      {step === "voice" && <VoiceStep nav={nav} onNext={() => go(1)} />}
      {step === "mic" && <MicStep nav={nav} current={current} onChoose={onChoose} heard={micHeard} onHeard={heard} onNext={() => go(1)} />}
      {step === "key" && <KeyStep nav={nav} current={current} onChoose={onChoose} onPressed={pressed} onLetGo={keyLetGo} onNext={() => go(1)} />}
      {step === "practice" && <PracticeStep nav={nav} next={next()} hotkey={current.hotkey} result={practice} onResult={setPractice} />}
      {step === "handsFree" && <HandsFreeStep nav={nav} next={next()} hotkey={current.hotkey} result={handsFree} onResult={setHandsFree} />}
      {step === "result" && <ResultStep nav={nav} next={next()} speaking={measured ?? TYPICAL_SPEAKING_RATE} typing={typing} spokeForReal={measured !== null} typedForReal={typedRate !== null} />}
      {step === "savings" && <SavingsStep nav={nav} speaking={measured ?? TYPICAL_SPEAKING_RATE} typing={typing} onMeasured={setTyping} onFinish={onFinish} />}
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

interface StepNav {
  nav: React.ReactNode;
}

const SOURCES = ["telegram", "instagram", "youtube", "friend", "search", "event", "other"] as const;
const USES = ["messages", "documents", "email", "ai", "code", "notes", "other"] as const;
const ROLES = ["student", "teacher", "developer", "office", "business", "government", "media", "other"] as const;

/**
 * Three quick questions, one at a time, on the left with the picture on the right. Choosing only
 * marks the answer; the short Continue button moves on, the same on all three. A wrong network
 * must not stand between someone and the app, so sending the answers never holds anything up.
 */
function AboutStep({ nav, onDone }: StepNav & { onDone: () => void }) {
  const t = useT();
  const [question, setQuestion] = useState(0);
  const [source, setSource] = useState<string | null>(null);
  const [uses, setUses] = useState<string[]>([]);
  const [role, setRole] = useState<string | null>(null);

  const finish = (answered: string | null) => {
    if (source || uses.length > 0 || answered) void recordSurvey(source, uses, answered).catch(() => {});
    onDone();
  };

  const radio = (values: readonly string[], prefix: "source" | "role", chosen: string | null, choose: (value: string) => void, label: string) => (
    <div className="chips about-chips" role="radiogroup" aria-label={label}>
      {values.map((value) => (
        <button key={value} type="button" role="radio" aria-checked={chosen === value} className="chip" onClick={() => choose(value)}>
          {t(`about.${prefix}.${value}` as MessageKey)}
        </button>
      ))}
    </div>
  );

  const answered = question === 0 ? source !== null : question === 1 ? uses.length > 0 : role !== null;
  const proceed = () => (question < 2 ? setQuestion(question + 1) : finish(role));

  return (
    <div className="setup-body split">
      <div className="split-left">
        {nav}
        <div className="about-box" key={question}>
          <div className="intro-dots" aria-hidden="true">
            <i className="on" />
            <i className={question > 0 ? "on" : ""} />
            <i className={question > 1 ? "on" : ""} />
          </div>
          {question === 0 && (
            <>
              <h1>{t("about.sourceTitle")}</h1>
              <p className="lead">{t("about.lead")}</p>
              {radio(SOURCES, "source", source, setSource, t("about.sourceTitle"))}
            </>
          )}
          {question === 1 && (
            <>
              <h1>{t("about.usesTitle")}</h1>
              <p className="lead">{t("about.usesBody")}</p>
              <div className="chips about-chips" role="group" aria-label={t("about.usesTitle")}>
                {USES.map((value) => (
                  <button
                    key={value}
                    type="button"
                    role="checkbox"
                    aria-checked={uses.includes(value)}
                    className="chip"
                    onClick={() => setUses((now) => (now.includes(value) ? now.filter((use) => use !== value) : [...now, value]))}
                  >
                    {t(`about.use.${value}`)}
                  </button>
                ))}
              </div>
            </>
          )}
          {question === 2 && (
            <>
              <h1>{t("about.roleTitle")}</h1>
              <p className="lead">{t("about.lead")}</p>
              {radio(ROLES, "role", role, setRole, t("about.roleTitle"))}
            </>
          )}
          <button type="button" className="btn solid about-next" data-action="next" disabled={!answered} onClick={proceed}>
            {t("setup.next")}
          </button>
          <button type="button" className="btn link about-skip" data-action="skip" onClick={() => finish(null)}>
            {t("about.skip")}
          </button>
        </div>
      </div>
      <div className="split-right painted">
        <Art name="setup-side.webp" />
      </div>
    </div>
  );
}

interface LanguagesStepProps extends StepNav {
  current: Settings;
  onChoose: (key: SettingKey, value: string) => void;
  onNext: () => void;
}

const LANGUAGE_NAME: Record<SpeechLanguage, MessageKey> = { uz: "settings.speechUzbek", ru: "settings.speechRussian" };

/**
 * Which languages the person speaks. Each has its own on-device model, and only the one the speech
 * setting names listens, so this sets that setting: Uzbek whenever it is ticked, as the setting
 * holds one language at a time. Both models come inside the app today, so each says the room it
 * takes rather than a download. The sizes are left out of a build that hears only in the cloud.
 */
function LanguagesStep({ nav, current, onChoose, onNext }: LanguagesStepProps) {
  const t = useT();
  const [chosen, setChosen] = useState<SpeechLanguage[]>(() => languagesOf(current.language_hints));
  const hints = hintsFor(chosen);

  const proceed = () => {
    if (!hints) return;
    if (hints !== current.language_hints) onChoose("language_hints", hints);
    onNext();
  };

  return (
    <div className="setup-body ribbons">
      <div className="center-screen">
        {nav}
        <h1>{t("setup.langTitle")}</h1>
        {current.on_device && <p className="lead">{t("setup.langBody")}</p>}
        <section className="float-card wide">
          <div className="lang-options" role="group" aria-label={t("setup.langTitle")}>
            {SPEECH_LANGUAGES.map((language) => {
              const on = chosen.includes(language);
              return (
                <button key={language} type="button" role="checkbox" aria-checked={on} className="lang-option" onClick={() => setChosen((now) => toggleLanguage(now, language))}>
                  <span className="lang-tick" aria-hidden="true">
                    {on && <Check size={12} strokeWidth={2.4} />}
                  </span>
                  <span className="lang-text">
                    <b>{t(LANGUAGE_NAME[language])}</b>
                    {current.on_device && <small>{t("setup.langOnDevice", { size: SPEECH_MODEL_MB[language] })}</small>}
                  </span>
                </button>
              );
            })}
          </div>
          <p className="float-note">{t("setup.langMixed")}</p>
          {chosen.length > 1 && <p className="float-note">{t("setup.langBoth")}</p>}
          <div className="float-actions">
            <button type="button" className="btn solid" data-action="next" disabled={!hints} onClick={proceed}>
              {t("setup.next")}
            </button>
          </div>
        </section>
        <p className="under-card" role="status">
          {hints ? " " : t("setup.langNone")}
        </p>
      </div>
    </div>
  );
}

/**
 * The voice donation question, asked once. Nothing is collected unless "I agree" is pressed;
 * "Not now" goes on with nothing sent, and the switch stays in Settings either way.
 */
function VoiceStep({ nav, onNext }: StepNav & { onNext: () => void }) {
  const t = useT();
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState(false);

  const agree = async () => {
    setBusy(true);
    try {
      await setVoiceDonation(true, VOICE_CONSENT_VERSION);
      onNext();
    } catch {
      setProblem(true);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="setup-body ribbons">
      <div className="center-screen">
        {nav}
        <h1>{t("donate.title")}</h1>
        <p className="lead">{t("donate.setupLead")}</p>
        <section className="float-card wide">
          <ul className="donate-points">
            <li>{t("donate.what")}</li>
            <li>{t("donate.why")}</li>
            <li>{t("donate.where")}</li>
            <li>{t("donate.controlSetup")}</li>
          </ul>
          <p className="float-note">
            <button type="button" className="btn link" onClick={() => void openLegalPage("privacy")}>
              {t("setup.readPrivacy")}
            </button>
          </p>
          <div className="float-actions">
            <button type="button" className="btn outline" data-action="skip" disabled={busy} onClick={onNext}>
              {t("donate.cancel")}
            </button>
            <button type="button" className="btn solid" data-action="next" disabled={busy} onClick={() => void agree()}>
              {t("donate.agree")}
            </button>
          </div>
        </section>
        <p className="under-card" role="status">
          {problem ? t("problem.donate") : " "}
        </p>
      </div>
    </div>
  );
}

interface MicStepProps extends StepNav {
  current: Settings;
  onChoose: (key: SettingKey, value: string) => void;
  heard: boolean;
  onHeard: () => void;
  onNext: () => void;
}

function MicStep({ nav, current, onChoose, heard, onHeard, onNext }: MicStepProps) {
  const t = useT();
  const [level, setLevel] = useState(0);
  const [failure, setFailure] = useState<string | null>(null);
  const [choosing, setChoosing] = useState(false);
  const mic = useSystemAccess()?.mic;
  // Allowed in the system's settings after a no: the test starts anew.
  const blocked = mic === "blocked";

  useEffect(() => {
    // The picker runs a meter of its own, and the microphone is only opened once.
    if (choosing) return;
    void micTestStart();
    const timer = setInterval(() => {
      void micLevel().then((reading) => {
        setLevel(reading.level);
        setFailure(reading.failure);
        if (reading.level >= HEARD_LEVEL) onHeard();
      });
    }, POLL_MS);
    return () => {
      clearInterval(timer);
      void micTestStop();
    };
  }, [onHeard, choosing, blocked]);

  const problem = micProblem(failure);

  return (
    <div className="setup-body ribbons">
      <div className="center-screen">
        {nav}
        <h1>{t("setup.micTitle")}</h1>
        <p className="lead">{t("setup.micBody")}</p>
        <section className="float-card">
          {problem ? (
            <div className="problem" role="alert">
              <p>{t(problem === "missing" ? "setup.micMissing" : problem === "busy" ? "setup.micBusy" : IS_MAC ? "mac.micBlocked" : "setup.micDenied")}</p>
              {(problem === "denied" || problem === "other") && (
                <button type="button" className="btn" onClick={() => void openMicSettings()}>
                  {t("setup.micOpenSettings")}
                </button>
              )}
            </div>
          ) : (
            <>
              <h2>{t(mic === "not_asked" ? "mac.micAsking" : "setup.micQuestion")}</h2>
              <div className="well" role="meter" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(level * 100)}>
                <Bars level={level} />
              </div>
            </>
          )}
          <div className="float-actions">
            <button type="button" className="btn" onClick={() => setChoosing(true)}>
              {t("setup.micChange")}
            </button>
            <button type="button" className="btn solid" data-action="next" disabled={!heard} onClick={onNext}>
              {t("setup.yes")}
            </button>
          </div>
        </section>
      </div>
      {choosing && <MicDialog current={current} onChoose={onChoose} onClose={() => setChoosing(false)} />}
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

interface KeyStepProps extends StepNav {
  current: Settings;
  onChoose: (key: SettingKey, value: string) => void;
  onPressed: () => void;
  onLetGo: () => void;
  onNext: () => void;
}

function KeyStep({ nav, current, onChoose, onPressed, onLetGo, onNext }: KeyStepProps) {
  const t = useT();
  const [held, setHeld] = useState(false);
  const [presses, setPresses] = useState(0);
  // A tap can come and go between two looks at the key, and it still has to show.
  const [flash, setFlash] = useState(false);
  const [waited, setWaited] = useState(false);
  const [broken, setBroken] = useState(false);
  const [changing, setChanging] = useState(false);
  const label = shortcutLabel(current.hotkey);

  useEffect(() => {
    // While the dialog is open the key is being chosen, not tried.
    if (changing) return;
    setWaited(false);
    keyTestStart().catch(() => setBroken(true));
    const timer = setInterval(() => {
      keyState()
        .then((key) => {
          setHeld(key.held);
          setPresses(key.presses);
        })
        .catch(() => setBroken(true));
    }, POLL_MS);
    const help = setTimeout(() => setWaited(true), KEY_HELP_AFTER_MS);
    return () => {
      clearInterval(timer);
      clearTimeout(help);
      keyTestStop().catch(() => {});
    };
  }, [changing, current.hotkey]);

  useEffect(() => {
    if (presses === 0) return;
    onPressed();
    setFlash(true);
    const timer = setTimeout(() => setFlash(false), KEY_FLASH_MS);
    return () => clearTimeout(timer);
  }, [presses, onPressed]);

  useEffect(() => {
    if (presses === 0 || held) return;
    const timer = setTimeout(onLetGo, KEY_STEP_LINGER_MS);
    return () => clearTimeout(timer);
  }, [presses, held, onLetGo]);

  const pressed = presses > 0;
  return (
    <div className="setup-body ribbons">
      <div className="center-screen">
        {nav}
        <h1>{t("setup.keyTitle")}</h1>
        <p className="lead">{withKeycap(t("setup.keyBody"), "plain", label)}</p>
        <section className="float-card wide">
          <h2>{t("setup.keyQuestion")}</h2>
          <div className="well key-well">
            <span className={held || flash ? "big-key lit" : "big-key"}>{label}</span>
          </div>
          <div className="float-actions">
            <button type="button" className="btn link" onClick={() => setChanging(true)}>
              <Pencil size={13} strokeWidth={1.6} />
              {t("setup.keyEdit")}
            </button>
            <span className="spring" />
            <button type="button" className="btn" onClick={() => setChanging(true)}>
              {t("setup.no")}
            </button>
            <button type="button" className="btn solid" data-action="next" disabled={!pressed} onClick={onNext}>
              {t("setup.yes")}
            </button>
          </div>
        </section>
        {broken ? (
          <p className="problem under-card" role="alert">
            {t("setup.keyProblem")}
          </p>
        ) : (
          <p className={pressed ? "under-card good" : "under-card"} role="status">
            {pressed ? t("setup.keyHeld") : waited ? t(IS_MAC ? "mac.keyHelp" : "setup.keyHelp") : " "}
          </p>
        )}
        <FnHint hotkey={current.hotkey} className="under-card" />
      </div>
      {changing && <ShortcutDialog current={current} onChoose={onChoose} onClose={() => setChanging(false)} />}
    </div>
  );
}

/** Watches for the first finished dictation since this step opened. */
function useDictationResult(onResult: (session: Session) => void) {
  const started = useRef(Date.now());
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    const timer = setInterval(() => {
      void recentSessions()
        .then((sessions) => {
          const latest = sessions.find((session) => session.startedAtMs >= started.current);
          if (!latest) return;
          if (latest.text && latest.state !== "failed") {
            setFailed(false);
            onResult(latest);
          } else if (latest.state === "failed") {
            setFailed(true);
          }
        })
        .catch(() => {});
    }, SESSION_POLL_MS);
    return () => clearInterval(timer);
  }, [onResult]);
  return failed;
}

interface PracticeStepProps extends StepNav {
  next: React.ReactNode;
  hotkey: string;
  result: Session | null;
  onResult: (session: Session) => void;
}

function PracticeStep({ nav, next, hotkey, result, onResult }: PracticeStepProps) {
  const t = useT();
  const failed = useDictationResult(onResult);
  const [text, setText] = useState("");
  const field = useRef<HTMLTextAreaElement>(null);
  const [later, setLater] = useState(false);
  const untyped = useSystemAccess()?.typing === false && !later;
  if (untyped) {
    return (
      <div className="setup-body ribbons">
        <div className="center-screen">
          {nav}
          <h1>{t("mac.typingHead")}</h1>
          <TypingAccess onLater={() => setLater(true)} />
        </div>
      </div>
    );
  }
  return (
    <div className="setup-body ribbons">
      <div className="center-screen">
        {nav}
        <h1>{withEmphasis(t("setup.practiceTitle"))}</h1>
        {/* An ordinary field in an ordinary window: this is the real insertion, not a pretend one. */}
        <section className="app-card" onClick={() => field.current?.focus()}>
          <div className="app-card-head">
            Telegram
          </div>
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
              {text === "" && <p className="chat-hint">{withKeycap(t("setup.practiceHint"), "plain", shortcutLabel(hotkey))}</p>}
              <SendHorizontal className="chat-send" size={14} strokeWidth={1.6} />
            </div>
          </div>
        </section>
        {failed && !result && (
          <p className="problem practice-note" role="alert">
            {t("setup.practiceFailed")}
          </p>
        )}
        {result && <div className="setup-bottom">{next}</div>}
      </div>
    </div>
  );
}

interface HandsFreeStepProps extends StepNav {
  next: React.ReactNode;
  hotkey: string;
  result: Session | null;
  onResult: (session: Session) => void;
}

function HandsFreeStep({ nav, next, hotkey, result, onResult }: HandsFreeStepProps) {
  const t = useT();
  const failed = useDictationResult(onResult);
  const [text, setText] = useState("");
  const field = useRef<HTMLTextAreaElement>(null);
  return (
    <div className="setup-body ribbons">
      <div className="center-screen">
        {nav}
        <h1>{withEmphasis(t("setup.handsTitle"))}</h1>
        <p className="lead">{t("setup.handsBody")}</p>
        <section className="app-card mail" onClick={() => field.current?.focus()}>
          <div className="app-card-head">
            Email
          </div>
          <div className="mail-line">
            <b>{t("setup.handsTo")}</b> {t("setup.handsToName")}
          </div>
          <div className="mail-line">
            <b>{t("setup.handsSubject")}</b> {t("setup.handsSubjectText")}
          </div>
          <div className="mail-body">
            <textarea ref={field} aria-label={t("setup.handsSubject")} autoFocus value={text} onChange={(event) => setText(event.target.value)} />
            {text === "" && (
              <div className="mail-hint">
                <b>{t("setup.handsTap")}</b>
                <span className="big-key">{shortcutLabel(hotkey)}</span>
                <span className="tap-dots" aria-hidden="true">
                  <i />
                  <i />
                </span>
              </div>
            )}
          </div>
        </section>
        {failed && !result && (
          <p className="problem practice-note" role="alert">
            {t("setup.practiceFailed")}
          </p>
        )}
        {result && <div className="setup-bottom">{next}</div>}
      </div>
    </div>
  );
}

interface ResultStepProps extends StepNav {
  /** Whether these came from this person, or are only what is typical. The label must say which. */
  spokeForReal: boolean;
  typedForReal: boolean;
  next: React.ReactNode;
  speaking: number;
  typing: number;
}

function ResultStep({ nav, next, speaking, typing, spokeForReal, typedForReal }: ResultStepProps) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const longest = Math.max(speaking, typing);
  return (
    <div className="setup-body ribbons">
      <div className="dark-result">
        {nav}
        <h1>{t("setup.resultTitle")}</h1>
        <p className="kicker">{t("setup.resultKicker")}</p>
        <div className="speed-compare">
          <label>{t(typedForReal ? "setup.resultTypingYours" : "setup.resultTyping")}</label>
          <div style={{ width: `${Math.max((typing / longest) * 427, 133)}px` }}>{t("setup.resultUnit", { count: typing })}</div>
        </div>
        <div className="speed-compare">
          <label>{t(spokeForReal ? "setup.resultVoice" : "setup.resultVoiceTypical")}</label>
          <div className="you" style={{ width: `${Math.max((speaking / longest) * 427, 133)}px` }}>
            {t("setup.resultUnit", { count: speaking })}
          </div>
        </div>
        <div className="times">
          <strong>{withEmphasis(t("setup.resultTimes", { times: formatDecimal(timesFaster(speaking, typing), locale) }))}</strong>
          <span>{t("setup.resultThan")}</span>
        </div>
        <div className="dark-bottom">{next}</div>
      </div>
    </div>
  );
}

interface SavingsStepProps extends StepNav {
  speaking: number;
  typing: number;
  onMeasured: (rate: number) => void;
  onFinish: () => void;
}

function SavingsStep({ nav, speaking, typing, onMeasured, onFinish }: SavingsStepProps) {
  const t = useT();
  const [hours, setHours] = useState(6);
  const [racing, setRacing] = useState(false);
  const saved = hoursSaved(hours, speaking, typing);
  return (
    <div className="setup-body ribbons">
      <div className="saving">
        {nav}
        <p className="kicker">{t("setup.savingKicker")}</p>
        <strong>{withEmphasis(t("setup.savingHours", { hours: saved }))}</strong>
        <p className="caption">{t("setup.savingCaption")}</p>
        <input
          type="range"
          min={1}
          max={12}
          step={1}
          aria-label={t("setup.savingCaption")}
          value={hours}
          style={{ "--filled": `${((hours - 1) / 11) * 100}%` } as React.CSSProperties}
          onChange={(event) => setHours(Number(event.target.value))}
        />
        <p className="caption-value">{t("setup.savingDay", { hours })}</p>
        <button type="button" className="try-typing" onClick={() => setRacing(true)}>
          {t("setup.savingTry")}
          <span>
            <ArrowRight size={13} strokeWidth={1.6} />
          </span>
        </button>
        <div className="setup-bottom">
          <button type="button" className="btn solid" data-action="next" onClick={onFinish}>
            {t("setup.finish")}
          </button>
        </div>
      </div>
      {racing && (
        <TypingRace
          speaking={speaking}
          onClose={() => setRacing(false)}
          onMeasured={(rate) => {
            onMeasured(rate);
            setRacing(false);
          }}
        />
      )}
    </div>
  );
}

interface TypingRaceProps {
  speaking: number;
  onClose: () => void;
  onMeasured: (rate: number) => void;
}

/** "Can you type faster than you dictate?", with the hard letters of Uzbek in the way. */
function TypingRace({ speaking, onClose, onMeasured }: TypingRaceProps) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const sample = t("setup.typingText");
  const [typed, setTyped] = useState("");
  const [left, setLeft] = useState(TYPING_TEST_SECONDS);
  const [running, setRunning] = useState(false);
  const field = useRef<HTMLTextAreaElement>(null);
  const done = left === 0;

  useEffect(() => {
    if (!running || done) return;
    const timer = setInterval(() => setLeft((now) => Math.max(now - 1, 0)), 1000);
    return () => clearInterval(timer);
  }, [running, done]);

  const again = () => {
    setTyped("");
    setLeft(TYPING_TEST_SECONDS);
    setRunning(false);
    field.current?.focus();
  };

  const good = correctLength(typed, sample);
  const elapsed = TYPING_TEST_SECONDS - left;
  const rate = typingRate(typed, sample, Math.max(elapsed, 1));

  return (
    <div className="scrim" role="dialog" aria-modal="true" aria-label={t("setup.typingTitle")}>
      <div className="typing">
        <button type="button" className="icon-btn" aria-label={t("window.close")} onClick={onClose}>
          <X size={15} strokeWidth={1.6} />
        </button>
        <h2>{withEmphasis(t("setup.typingTitle"))}</h2>
        <div className="typing-text" lang={locale} onClick={() => field.current?.focus()}>
          <span className="typed">{sample.slice(0, good)}</span>
          {typed.length > good && <span className="wrong">{sample.slice(good, typed.length)}</span>}
          <span className="caret" />
          {sample.slice(Math.max(good, typed.length))}
          <textarea
            ref={field}
            aria-label={t("setup.typingTitle")}
            autoFocus
            spellCheck={false}
            disabled={done}
            value={typed}
            onChange={(event) => {
              if (!running) setRunning(true);
              setTyped(event.target.value);
            }}
          />
        </div>
        <div className="typing-stats">
          <div>
            <strong>{formatNumber(running ? rate : speaking)}</strong>
            <span>{t(running ? "setup.typingYours" : "setup.typingSpeaking")}</span>
          </div>
          <div>
            <strong>{left}</strong>
            <span>{t("setup.typingSeconds")}</span>
          </div>
        </div>
        <div className="typing-actions">
          <button type="button" className="btn solid" disabled={!done} onClick={() => onMeasured(rate)}>
            {t("setup.typingRecalc")}
          </button>
          <button type="button" className="btn link" onClick={again}>
            <RotateCcw size={13} strokeWidth={1.6} />
            {t("setup.typingAgain")}
          </button>
        </div>
      </div>
    </div>
  );
}
