import { useEffect, useState } from "react";
import { LIST_STEPS } from "./AccessDemo";
import { type SystemAccess, askForTyping, guideHide, guideShow, openAgain, openMicSettings, systemAccess } from "./api";
import { type MessageKey, useT } from "./i18n";
import { rememberTyping, wantsTyping } from "./later";
import { IS_LINUX, IS_MAC } from "./shortcut";

const LOOK_MS = 700;
/** Long enough to find the switch and turn it on. */
const LATE_MS = 15_000;

/** What macOS or Wayland allows Yozma, looked at again and again: it changes elsewhere. Null on Windows. */
export function useSystemAccess(): SystemAccess | null {
  const [access, setAccess] = useState<SystemAccess | null>(null);
  useEffect(() => {
    if (!IS_MAC && !IS_LINUX) return;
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

/** While `on`, the steps stay over the system's settings, which open right on top of this window. */
export function useGuide(on: boolean) {
  useEffect(() => {
    if (!on) return;
    void guideShow().catch(() => undefined);
    return () => void guideHide().catch(() => undefined);
  }, [on]);
}

/** What it takes on this macOS, in the same words everywhere. */
export const autoNote = (access: SystemAccess): MessageKey => (access.picker ? "typing.autoList" : "typing.autoSwitch");
export const askLabel = (access: SystemAccess): MessageKey => (access.picker ? "typing.together" : "mac.typingAsk");

/** Beside the settings it opens. Whoever shows it goes on by itself once `typing` is `all`. */
export function TypingHelp({ access, onLater, onOpenAgain }: { access: SystemAccess; onLater: () => void; onOpenAgain: () => void }) {
  const t = useT();
  const [late, setLate] = useState(false);
  useGuide(true);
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
          {LIST_STEPS.map((step) => (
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
        {late && !IS_LINUX && (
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
  // Without it Wayland keeps even the dictation key from Yozma, wanted or not.
  return access.typing === "no" && (wanted || IS_LINUX) ? "lost" : null;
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
      {problem === "lost" && !IS_LINUX && (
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
