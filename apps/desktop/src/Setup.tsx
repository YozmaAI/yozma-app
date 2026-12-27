import { ArrowLeft, ChevronRight, CircleHelp } from "lucide-react";
import { Fragment, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { CONTACT_EMAIL } from "../../../packages/shared/src/plans";
import { SignInButtons, useAuthState } from "./AccountPanel";
import { Art } from "./Art";
import {
  type AuthState,
  type LoginCheck,
  type Referral,
  type Session,
  type SettingKey,
  type Settings,
  checkLogin,
  copyText,
  firstTryWaits,
  openAgain,
  openLegalPage,
  signOut,
  used,
} from "./api";
import { LOCALES, LOCALE_NAMES, type Locale, useT } from "./i18n";
import { loadReferral, rememberInviteShown } from "./invite";
import { rememberAsked, rememberTyping } from "./later";
import { Select } from "./Select";
import {
  STAGES,
  type SignIn,
  type Step,
  TYPICAL_SPEAKING_RATE,
  TYPICAL_TYPING_RATE,
  firstName,
  isSkippable,
  keepStep,
  languageOf,
  progressOf,
  setupDoneElsewhere,
  signInStatus,
  speakingRate,
  speechFor,
  stageState,
  stepsFor,
  takeKeptStep,
  usedName,
} from "./setup-flow";
import { DataStep, RoleStep, SourceStep, UsesStep } from "./SetupAbout";
import { AccessStep } from "./SetupAccess";
import { KeyStep, LanguagesStep, MicStep } from "./SetupChecks";
import { PlanStep, ResultStep, SavingsStep, ShareStep } from "./SetupFinale";
import { EmailStep, ListStep, MessageStep } from "./SetupLearn";
import { IS_LINUX, IS_MAC } from "./shortcut";
import { AccessNotice, useSystemAccess } from "./SystemAccess";
import { WindowButtons } from "./WindowButtons";

/** Never so short that it only flashes by. */
const PREPARING_MS = 1100;
const LEARNING: Step[] = ["message", "email", "list"];
const NIGHT: Step[] = ["result", "savings"];

type Lesson = "message" | "email" | "list";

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
  // `?step=key` opens one step directly when looking at the page in a browser. Never in a build.
  const [kept] = useState(takeKeptStep);
  const [step, setStep] = useState<Step>(() => (import.meta.env.DEV ? (new URLSearchParams(location.search).get("step") as Step | null) : null) ?? kept ?? "signIn");
  const [preparing, setPreparing] = useState(false);
  const [lessons, setLessons] = useState<Partial<Record<Lesson, Session>>>({});
  const [check, setCheck] = useState<LoginCheck | null>(null);
  const [invite, setInvite] = useState<Referral | null>(null);
  // Measured in the typing race, if anyone runs it.
  const [typedRate, setTypedRate] = useState<number | null>(null);
  // The speech language follows the language of the screens until it is chosen by itself.
  const [speechChosen, setSpeechChosen] = useState(false);

  const keptLogin = state?.signedIn;
  const signIn = signInStatus(keptLogin, check);
  const profile = check?.status === "verified" ? check.account : null;
  // The question stays on the screen while its answer is being written down.
  const askVoice = (profile?.voiceDonationEnabled === true && current.voice_donation !== "on") || step === "data";
  const steps = useMemo(() => stepsFor(state?.available ?? true, { askVoice, invites: invite !== null || step === "invite" }), [state?.available, askVoice, invite, step]);
  const index = Math.max(steps.indexOf(step), 0);

  // A build without a backend has no first steps to wait on.
  useEffect(() => {
    if (state && !steps.includes(step)) setStep("access");
  }, [state, steps, step]);

  const signedIn = signIn === "verified";
  useEffect(() => {
    if (!signedIn) return;
    let live = true;
    void loadReferral().then((info) => live && setInvite(info));
    return () => {
      live = false;
    };
  }, [signedIn]);

  // While there is something to say, the page takes the text by itself where typing is not allowed.
  const learning = LEARNING.includes(step);
  useEffect(() => {
    if (!learning) return;
    void firstTryWaits(true).catch(() => undefined);
    return () => void firstTryWaits(false).catch(() => undefined);
  }, [learning]);

  useEffect(() => used(usedName(step)), [step]);

  const finishing = useRef(false);
  const finish = useCallback(async () => {
    if (finishing.current) return;
    finishing.current = true;
    if (IS_MAC || IS_LINUX) rememberTyping(access?.typing === "all");
    // Asked here, answered or passed over: not asked again on the first page.
    rememberAsked(profile?.voiceDonationEnabled ? ["source", "handsFree", "voice"] : ["source", "handsFree"]);
    if (invite) rememberInviteShown(Date.now());
    if (await onFinish()) return used("setup.done");
    finishing.current = false;
    setProblem(t("problem.save"));
  }, [onFinish, t, access?.typing, profile?.voiceDonationEnabled, invite]);

  const back = () => {
    setProblem(null);
    setStep(steps[index - 1] ?? steps[0]!);
  };
  const forward = () => {
    setProblem(null);
    if (step === "signIn") setPreparing(true);
    const next = steps[index + 1];
    if (next) setStep(next);
    else void finish();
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
  const choose = (key: SettingKey, value: string) => {
    if (key === "language_hints") setSpeechChosen(true);
    onChoose(key, value);
  };

  const keepLesson = useCallback((lesson: Lesson, said: Session | null) => setLessons((now) => ({ ...now, [lesson]: said ?? undefined })), []);
  const saidMessage = useCallback((said: Session | null) => keepLesson("message", said), [keepLesson]);
  const saidEmail = useCallback((said: Session | null) => keepLesson("email", said), [keepLesson]);
  const saidList = useCallback((said: Session | null) => keepLesson("list", said), [keepLesson]);

  const lesson = step === "message" || step === "email" || step === "list" ? lessons[step] : undefined;
  const backButton = index > 0 && (
    <button type="button" className="setup-back" data-action="back" onClick={back}>
      <ArrowLeft size={13} strokeWidth={1.6} />
      {t("setup.back")}
    </button>
  );
  const nav = (
    <>
      {backButton}
      {isSkippable(step) && !lesson && (
        <button type="button" className="setup-skip" data-action="skip" onClick={forward}>
          {t("setup.skip")}
        </button>
      )}
    </>
  );

  const measured = speakingRate(Object.values(lessons).filter((said): said is Session => said !== undefined));
  const speaking = measured ?? TYPICAL_SPEAKING_RATE;
  const typing = typedRate ?? TYPICAL_TYPING_RATE;
  const learn = { nav, onNext: forward, hotkey: current.hotkey, language: languageOf(current.language_hints), locale: current.locale };
  const checks = { nav, onNext: forward, current, onChoose: choose };

  return (
    <main className={NIGHT.includes(step) ? "setup dark" : "setup"} data-step={step}>
      <header className="setup-top" data-tauri-drag-region>
        <ol className="setup-steps" aria-hidden="true" data-tauri-drag-region>
          {STAGES.filter((stage) => stage.steps.some((name) => steps.includes(name))).map((stage, position) => (
            <Fragment key={stage.label}>
              {position > 0 && <ChevronRight size={14} strokeWidth={stageState(stage, step) === "later" ? 1.4 : 2} className={stageState(stage, step)} />}
              <li className={stageState(stage, step)}>{t(stage.label)}</li>
            </Fragment>
          ))}
        </ol>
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
      <div className="setup-progress" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={progressOf(step, steps)}>
        <div style={{ width: `${progressOf(step, steps)}%` }} />
      </div>

      {problem && (
        <p className="problem setup-problem" role="alert">
          {problem}
        </p>
      )}

      <AccessNotice only="misplaced" />

      {preparing ? (
        <Preparing ready={invite !== null} onDone={() => setPreparing(false)} />
      ) : (
        // Each step starts anew, and comes in as a page does.
        <Fragment key={step}>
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
          {step === "source" && <SourceStep nav={nav} onNext={forward} name={firstName(profile?.displayName)} />}
          {step === "role" && <RoleStep nav={nav} onNext={forward} />}
          {step === "uses" && <UsesStep nav={nav} onNext={forward} />}
          {step === "data" && <DataStep nav={nav} onNext={forward} current={current} />}
          {step === "access" && (
            <AccessStep
              nav={nav}
              backOnly={backButton}
              onNext={forward}
              access={access}
              onOpenAgain={() => {
                keepStep("access");
                void openAgain();
              }}
            />
          )}
          {step === "mic" && <MicStep {...checks} mic={access?.mic ?? null} />}
          {step === "languages" && <LanguagesStep {...checks} />}
          {step === "key" && <KeyStep {...checks} />}
          {step === "message" && <MessageStep {...learn} said={lessons.message ?? null} onSaid={saidMessage} />}
          {step === "email" && <EmailStep {...learn} said={lessons.email ?? null} onSaid={saidEmail} />}
          {step === "list" && <ListStep {...learn} said={lessons.list ?? null} onSaid={saidList} />}
          {step === "result" && <ResultStep nav={nav} onNext={forward} speaking={speaking} typing={typing} spokeForReal={measured !== null} typedForReal={typedRate !== null} />}
          {step === "savings" && <SavingsStep nav={nav} onNext={forward} speaking={speaking} typing={typing} onMeasured={setTypedRate} />}
          {step === "plan" && <PlanStep nav={nav} onNext={forward} account={profile} onDevice={current.on_device} />}
          {step === "invite" && invite && <ShareStep nav={nav} onNext={forward} info={invite} />}
        </Fragment>
      )}

      {!preparing && <Help />}
    </main>
  );
}

/** The moment between signing in and the first question, in which the account's own things arrive. */
function Preparing({ ready, onDone }: { ready: boolean; onDone: () => void }) {
  const t = useT();
  const done = useRef(onDone);
  done.current = onDone;
  useEffect(() => {
    const timer = setTimeout(() => done.current(), PREPARING_MS);
    return () => clearTimeout(timer);
  }, []);
  return (
    <div className="setup-body preparing" role="status">
      <Art name="logo.png" />
      <h1>{t("setup.preparing")}</h1>
      <div className={ready ? "preparing-bar ready" : "preparing-bar"} aria-hidden="true">
        <i />
      </div>
    </div>
  );
}

/** Where to turn, on every step, without leaving it. */
function Help() {
  const t = useT();
  const [open, setOpen] = useState(false);
  const [copied, setCopied] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return setCopied(false);
    const close = (event: Event) => {
      if (event instanceof KeyboardEvent ? event.key === "Escape" : !box.current?.contains(event.target as Node)) setOpen(false);
    };
    window.addEventListener("keydown", close);
    window.addEventListener("pointerdown", close);
    return () => {
      window.removeEventListener("keydown", close);
      window.removeEventListener("pointerdown", close);
    };
  }, [open]);
  return (
    <div className="setup-help" ref={box}>
      {open && (
        <div className="help-box" role="dialog" aria-label={t("setup.help")}>
          <p>{t("setup.helpBody")}</p>
          <b>{CONTACT_EMAIL}</b>
          <button type="button" className="btn" onClick={() => void copyText(CONTACT_EMAIL).then(() => setCopied(true), () => undefined)}>
            {t(copied ? "invite.copied" : "setup.helpCopy")}
          </button>
        </div>
      )}
      <button type="button" className="help-pill" aria-expanded={open} onClick={() => setOpen(!open)}>
        <CircleHelp size={13} strokeWidth={1.8} />
        {t("setup.help")}
      </button>
    </div>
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
