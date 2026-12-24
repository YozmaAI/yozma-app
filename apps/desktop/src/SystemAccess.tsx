import { useEffect, useState } from "react";
import { type SystemAccess, askForTyping, openAgain, openMicSettings, systemAccess } from "./api";
import { useT } from "./i18n";
import { keepStep } from "./setup-flow";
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

/** Typing the text into other apps needs one switch in the Mac's settings. Asked once, and never in the way. */
export function TypingAccess({ onLater }: { onLater: () => void }) {
  const t = useT();
  const [asked, setAsked] = useState(false);
  const [late, setLate] = useState(false);
  useEffect(() => {
    if (!asked) return;
    const timer = setTimeout(() => setLate(true), LATE_MS);
    return () => clearTimeout(timer);
  }, [asked]);
  return (
    <section className="float-card wide typing-access">
      <h2>{t("mac.typingTitle")}</h2>
      <p>{t(asked ? "mac.typingSwitch" : "mac.typingBody")}</p>
      {late && <p className="muted">{t("mac.typingLate")}</p>}
      <div className="float-actions">
        <button type="button" className="btn link" onClick={onLater}>
          {t("mac.later")}
        </button>
        <span className="spring" />
        {late && (
          <button
            type="button"
            className="btn"
            onClick={() => {
              keepStep("practice");
              void openAgain();
            }}
          >
            {t("mac.openAgain")}
          </button>
        )}
        <button
          type="button"
          className="btn solid"
          onClick={() => {
            setAsked(true);
            askForTyping().catch(() => undefined);
          }}
        >
          {t("mac.typingAsk")}
        </button>
      </div>
    </section>
  );
}

/** What stands in the way on this Mac, the worst first; nothing when all is well. */
export function accessProblem(access: SystemAccess | null): "misplaced" | "mic" | "typing" | null {
  if (access === null) return null;
  if (access.misplaced) return "misplaced";
  // Not asked yet is no problem: the first dictation asks.
  if (access.mic === "blocked") return "mic";
  return access.typing ? null : "typing";
}

const NOTICES = { misplaced: "mac.misplaced", mic: "mac.micBlocked", typing: "mac.typingMissing" } as const;

/** On the first page, for whoever is past the setup: an update can cost a permission. */
export function AccessNotice({ only }: { only?: "misplaced" }) {
  const t = useT();
  const problem = accessProblem(useSystemAccess());
  if (problem === null || (only && problem !== only)) return null;
  return (
    <div className={`${problem === "typing" ? "good-note" : "problem"} access-notice`} role="status">
      <p>{t(NOTICES[problem])}</p>
      {problem !== "misplaced" && (
        <button type="button" className="btn" onClick={() => void (problem === "typing" ? askForTyping() : openMicSettings())}>
          {t(problem === "typing" ? "mac.typingAsk" : "setup.micOpenSettings")}
        </button>
      )}
    </div>
  );
}
