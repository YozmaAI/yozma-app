import { useEffect, useState } from "react";
import { type SystemAccess, askForTyping, openAgain, openMicSettings, systemAccess } from "./api";
import { type MessageKey, useT } from "./i18n";
import { rememberTyping, wantsTyping } from "./later";
import { IS_MAC } from "./shortcut";

const LOOK_MS = 700;
/** Long enough to find the switch and turn it on. */
const LATE_MS = 15_000;

/** What macOS allows Yozma, looked at again and again: it changes in another app. Null elsewhere. */
export function useSystemAccess(): SystemAccess | null {
  const [access, setAccess] = useState<SystemAccess | null>(null);
  useEffect(() => {
    if (!IS_MAC) return;
    let current = true;
    const look = () => void systemAccess().then((now) => current && setAccess(now), () => undefined);
    look();
    const timer = setInterval(look, LOOK_MS);
    return () => {
      current = false;
      clearInterval(timer);
    };
  }, []);
  return access;
}

type Way = "copy" | "auto";

/** The setup's last question on a Mac. Copying asks for nothing, so it is never a dead end. */
export function TypingChoice({ access, onCopy, onOpenAgain }: { access: SystemAccess; onCopy: () => void; onOpenAgain: () => void }) {
  const t = useT();
  // With one switch to turn on, typing is the better start; with a long list to go through, copying is.
  const ways: Way[] = access.picker ? ["copy", "auto"] : ["auto", "copy"];
  const [chosen, setChosen] = useState<Way>(ways[0]!);
  const [helping, setHelping] = useState(false);
  if (helping || access.typing === "chosen") {
    return <TypingHelp access={access} onLater={onCopy} onOpenAgain={onOpenAgain} />;
  }
  return (
    <>
      <h1>{t("typing.title")}</h1>
      <p className="lead">{t("typing.lead")}</p>
      <div className="way-options" role="radiogroup" aria-label={t("typing.title")}>
        {ways.map((way) => (
          <button key={way} type="button" role="radio" aria-checked={chosen === way} className="way-option" onClick={() => setChosen(way)}>
            <i aria-hidden="true" />
            <span>
              <b>{t(way === "copy" ? "typing.copy" : "typing.auto")}</b>
              <small>{t(way === "copy" ? "typing.copyNote" : autoNote(access))}</small>
            </span>
          </button>
        ))}
      </div>
      <button type="button" className="btn solid big way-go" data-action="next" onClick={chosen === "copy" ? onCopy : () => setHelping(true)}>
        {t(chosen === "copy" ? "typing.start" : askLabel(access))}
      </button>
    </>
  );
}

/** What it takes on this macOS, in the same words everywhere. */
export const autoNote = (access: SystemAccess): MessageKey => (access.picker ? "typing.autoList" : "typing.autoSwitch");
export const askLabel = (access: SystemAccess): MessageKey => (access.picker ? "typing.together" : "mac.typingAsk");

const GUIDE: MessageKey[] = ["typing.step1", "typing.step2", "typing.step3", "typing.step4", "typing.step5", "typing.step6"];

/** Beside the settings it opens. Whoever shows it goes on by itself once `typing` is `all`. */
export function TypingHelp({ access, onLater, onOpenAgain }: { access: SystemAccess; onLater: () => void; onOpenAgain: () => void }) {
  const t = useT();
  const [late, setLate] = useState(false);
  useEffect(() => {
    askForTyping().catch(() => undefined);
    const timer = setTimeout(() => setLate(true), LATE_MS);
    return () => clearTimeout(timer);
  }, []);
  const chosen = access.typing === "chosen";
  return (
    <>
      <h1>{t(access.picker ? "typing.guideTitle" : "typing.switchTitle")}</h1>
      <p className={chosen ? "problem guide-chosen" : "lead"}>{t(chosen ? "typing.chosen" : access.picker ? "typing.guideLead" : "typing.switchBody")}</p>
      {access.picker && (
        <ol className="guide-steps">
          {GUIDE.map((step) => (
            <li key={step}>{t(step)}</li>
          ))}
        </ol>
      )}
      <p className="guide-why">{t("typing.why")}</p>
      {late && <p className="guide-why">{t("mac.typingLate")}</p>}
      <div className="guide-actions">
        <button type="button" className="btn link" data-action="skip" onClick={onLater}>
          {t("typing.later")}
        </button>
        <button type="button" className="btn" onClick={() => void askForTyping()}>
          {t("typing.openSettings")}
        </button>
        {late && (
          <button type="button" className="btn" onClick={onOpenAgain}>
            {t("mac.openAgain")}
          </button>
        )}
      </div>
    </>
  );
}

/** The same help from the Hub, opened by a press and closed by the permission. */
export function TypingDialog({ access, onClose }: { access: SystemAccess; onClose: () => void }) {
  const t = useT();
  const done = access.typing === "all";
  useEffect(() => {
    if (!done) return;
    rememberTyping(true);
    onClose();
  }, [done, onClose]);
  return (
    <div className="scrim" role="dialog" aria-modal="true" aria-label={t("settings.typing")} onClick={(event) => event.target === event.currentTarget && onClose()}>
      <div className="dialog wide typing-dialog">
        <TypingHelp access={access} onLater={onClose} onOpenAgain={() => void openAgain()} />
      </div>
    </div>
  );
}

type Problem = "misplaced" | "mic" | "chosen" | "lost";

/**
 * What stands in the way on this Mac, the worst first; nothing when all is well. Copying the text is a
 * choice, not a problem, unless it was typed before (`wanted`) or was meant to be (`chosen`).
 */
export function accessProblem(access: SystemAccess | null, wanted: boolean): Problem | null {
  if (access === null) return null;
  if (access.misplaced) return "misplaced";
  // Not asked yet is no problem: the first dictation asks.
  if (access.mic === "blocked") return "mic";
  if (access.typing === "chosen") return "chosen";
  return access.typing === "no" && wanted ? "lost" : null;
}

const NOTICES: Record<Problem, MessageKey> = { misplaced: "mac.misplaced", mic: "mac.micBlocked", chosen: "mac.typingChosen", lost: "mac.typingLost" };

/** On the first page, for whoever is past the setup: an update can cost a permission. */
export function AccessNotice({ only }: { only?: "misplaced" }) {
  const t = useT();
  const access = useSystemAccess();
  const [wanted, setWanted] = useState(wantsTyping);
  const [helping, setHelping] = useState(false);
  const typed = !only && access?.typing === "all";
  useEffect(() => {
    if (!typed) return;
    rememberTyping(true);
    setWanted(true);
  }, [typed]);
  const problem = accessProblem(access, wanted);
  if (access === null || problem === null || (only && problem !== only)) return null;
  const typing = problem === "chosen" || problem === "lost";
  return (
    <div className={`${typing ? "good-note" : "problem"} access-notice`} role="status">
      <p>{t(NOTICES[problem])}</p>
      {problem === "lost" && (
        <button
          type="button"
          className="btn link"
          onClick={() => {
            rememberTyping(false);
            setWanted(false);
          }}
        >
          {t("later.no")}
        </button>
      )}
      {typing && (
        <button type="button" className="btn" onClick={() => setHelping(true)}>
          {t(problem === "chosen" ? "typing.fix" : askLabel(access))}
        </button>
      )}
      {problem === "mic" && (
        <button type="button" className="btn" onClick={() => void openMicSettings()}>
          {t("setup.micOpenSettings")}
        </button>
      )}
      {helping && <TypingDialog access={access} onClose={() => setHelping(false)} />}
    </div>
  );
}
