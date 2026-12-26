import { Check, Info, LoaderCircle } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { AccessDemo, type Demo } from "./AccessDemo";
import { type SystemAccess, askForTyping, hubToFront, micLevel, micTestStart, micTestStop, openMicSettings } from "./api";
import { useT } from "./i18n";
import { micProblem } from "./setup-flow";
import { NextButton, Split, type StepProps } from "./SetupAbout";
import { Chest } from "./SetupPictures";
import { IS_LINUX, IS_MAC } from "./shortcut";
import { useGuide } from "./SystemAccess";

/** Long enough to go through the longest of the lists. After that, opening Yozma anew may help. */
const LATE_MS = 45_000;
/** On Windows a blocked microphone only shows when one is opened: for this long, and again while it is blocked. */
const MIC_LOOK_MS = 1200;
const MIC_LOOK_AGAIN_MS = 2500;

/** Whether Windows gives Yozma the microphone, found by opening it for a moment. Nothing is kept of it. */
function useWindowsMic(): { state: "looking" | "given" | "blocked"; failure: string | null } {
  const [found, setFound] = useState<{ state: "looking" | "given" | "blocked"; failure: string | null }>({ state: "looking", failure: null });
  useEffect(() => {
    if (IS_MAC) return;
    let timer: ReturnType<typeof setTimeout>;
    let live = true;
    const look = () => {
      void micTestStart().catch(() => undefined);
      timer = setTimeout(() => {
        void micLevel()
          .then((reading) => {
            void micTestStop().catch(() => undefined);
            if (!live) return;
            setFound({ state: reading.failure ? "blocked" : "given", failure: reading.failure });
            if (reading.failure) timer = setTimeout(look, MIC_LOOK_AGAIN_MS);
          })
          .catch(() => undefined);
      }, MIC_LOOK_MS);
    };
    look();
    return () => {
      live = false;
      clearTimeout(timer);
      void micTestStop().catch(() => undefined);
    };
  }, []);
  return found;
}

interface AccessStepProps extends StepProps {
  /** Null on Windows, which lets Yozma type without being asked. X11 does too, but is asked. */
  access: SystemAccess | null;
  /** For the end, where there is nothing left to pass over. */
  backOnly: React.ReactNode;
  onOpenAgain: () => void;
}

/** Given, or done without: one line and a tick. */
function Given({ children }: { children: React.ReactNode }) {
  return (
    <li className="permission done">
      {children}
      <Check size={15} strokeWidth={2.2} />
    </li>
  );
}

interface PermissionProps {
  title: string;
  body: string;
  open: boolean;
  waiting: boolean;
  why?: string;
  problem?: string | null;
  /** A word of help, not a fault. */
  hint?: string | null;
  action: string;
  onAllow: () => void;
  children?: React.ReactNode;
}

/** One line until its turn comes, then with a button of its own. */
function Permission({ title, body, open, waiting, why, problem, hint, action, onAllow, children }: PermissionProps) {
  const t = useT();
  const [explained, setExplained] = useState(false);
  if (!open) return <li className="permission">{title}</li>;
  return (
    <li className="permission open">
      <b>{title}</b>
      <p>{body}</p>
      {problem && (
        <p className="permission-problem" role="alert">
          {problem}
        </p>
      )}
      {hint && <p role="status">{hint}</p>}
      <div className="permission-actions">
        <button type="button" className="btn solid" data-action="allow" onClick={onAllow}>
          {action}
          {waiting && <LoaderCircle className="spin" size={13} strokeWidth={2.2} />}
        </button>
        {why && (
          <button type="button" className="icon-btn" aria-label={t("access.why")} aria-expanded={explained} title={t("access.why")} onClick={() => setExplained(!explained)}>
            <Info size={16} strokeWidth={1.7} />
          </button>
        )}
        {children}
      </div>
      {explained && <p className="permission-why">{why}</p>}
    </li>
  );
}

/**
 * The two permissions, one after the other, each with what the system will show played beside it.
 * Typing can be put off, since the text is copied without it. The microphone cannot be done without,
 * only passed over for now.
 */
export function AccessStep({ nav, backOnly, access, onOpenAgain, onNext }: AccessStepProps) {
  const t = useT();
  const windowsMic = useWindowsMic();
  const [asked, setAsked] = useState<"typing" | "mic" | null>(null);
  const [putOff, setPutOff] = useState(false);
  const [late, setLate] = useState(false);

  const typing = access?.typing ?? (IS_MAC ? "no" : "all");
  const mic = IS_MAC ? (access?.mic ?? "not_asked") : windowsMic.state;
  const types = typing === "all";
  const hears = mic === "given";
  const typingOpen = !types && !putOff;
  const waiting = typingOpen && asked === "typing";
  useGuide(waiting);

  useEffect(() => {
    if (!waiting) return setLate(false);
    const timer = setTimeout(() => setLate(true), LATE_MS);
    return () => clearTimeout(timer);
  }, [waiting]);

  // Given in the settings, which are still in front: Yozma comes back by itself.
  const had = useRef({ types, hears });
  useEffect(() => {
    if (asked !== null && ((types && !had.current.types) || (hears && !had.current.hears))) {
      void hubToFront().catch(() => undefined);
      setAsked(null);
    }
    had.current = { types, hears };
  }, [types, hears, asked]);

  // Opened only to make macOS ask: not to stay open once it has.
  useEffect(() => {
    if (!IS_MAC) return;
    if (hears) void micTestStop().catch(() => undefined);
    return () => void micTestStop().catch(() => undefined);
  }, [hears]);

  const askMic = () => {
    setAsked("mic");
    if (mic === "blocked") return void openMicSettings();
    // Opening it is what makes macOS ask.
    void micTestStop()
      .then(micTestStart)
      .catch(() => undefined);
  };

  const trouble = IS_MAC ? null : micProblem(windowsMic.failure);
  const micTrouble =
    mic !== "blocked" ? null : IS_MAC ? t("mac.micBlocked") : t(trouble === "missing" ? "setup.micMissing" : trouble === "busy" ? "setup.micBusy" : "setup.micDenied");

  const typed = t(types ? "access.typingDone" : "access.typingPut");
  // Nothing is known in the first moment, and a question that is already answered must not flash by.
  if ((IS_MAC || IS_LINUX) && access === null) return <div className="setup-body split" />;
  if (hears && !typingOpen) {
    return (
      <Split nav={backOnly} title={t("access.thanks")} lead={t("access.thanksBody")} picture={<Chest done />} footer={<NextButton onNext={onNext} />}>
        <ul className="permissions">
          <Given>{typed}</Given>
          <Given>{t("access.micDone")}</Given>
        </ul>
      </Split>
    );
  }

  const demo: Demo = typingOpen ? (access?.picker ? "macList" : "macSwitch") : IS_MAC ? "macMic" : "windowsMic";
  // What was refused once is given in the settings, and the question of the first time is not shown again.
  const refused = IS_MAC && !typingOpen && mic === "blocked";
  // On Linux the desktop's own window asks for the password, and each desktop draws it its own way.
  const plain = refused || IS_LINUX;
  return (
    <Split nav={nav} title={t("access.title")} picture={plain ? <Chest /> : <AccessDemo demo={demo} />} footer={null}>
      <ul className="permissions">
        {typingOpen ? (
          <Permission
            title={t("access.typing")}
            body={typing === "chosen" ? t("typing.chosen") : t("access.typingBody")}
            open
            waiting={waiting}
            why={t("typing.why")}
            action={waiting ? t("typing.openSettings") : t("access.allow")}
            hint={late ? t("mac.typingLate") : null}
            onAllow={() => {
              setAsked("typing");
              void askForTyping().catch(() => undefined);
            }}
          >
            {late && !IS_LINUX && (
              <button type="button" className="btn" onClick={onOpenAgain}>
                {t("mac.openAgain")}
              </button>
            )}
            <button type="button" className="btn link" data-action="later" onClick={() => setPutOff(true)}>
              {t("typing.later")}
            </button>
          </Permission>
        ) : (
          <Given>{typed}</Given>
        )}
        {hears ? (
          <Given>{t("access.micDone")}</Given>
        ) : (
          <Permission
            title={t("access.mic")}
            body={mic === "looking" ? t("access.checking") : t("access.micBody")}
            open={!typingOpen}
            waiting={mic === "looking" || asked === "mic"}
            problem={micTrouble}
            action={mic === "blocked" ? t("setup.micOpenSettings") : t("access.allow")}
            onAllow={askMic}
          />
        )}
      </ul>
    </Split>
  );
}
