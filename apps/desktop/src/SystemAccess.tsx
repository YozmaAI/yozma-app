import { useEffect, useState } from "react";
import { type SystemAccess, askForKeys, openAgain, openKeysSettings, openMicSettings, systemAccess } from "./api";
import { withKeycap } from "./Keycap";
import { type MessageKey, useT } from "./i18n";
import { keepStep } from "./setup-flow";
import { IS_MAC, shortcutLabel } from "./shortcut";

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

const STEPS: MessageKey[] = ["mac.keysStep1", "mac.keysStep2", "mac.keysStep3"];

/** Without this permission a Mac never tells Yozma that the key was pressed: said here, with what to do. */
export function KeysAccess({ hotkey }: { hotkey: string }) {
  const t = useT();
  const [asked, setAsked] = useState(false);
  const [late, setLate] = useState(false);
  useEffect(() => {
    if (!asked) return;
    const timer = setTimeout(() => setLate(true), LATE_MS);
    return () => clearTimeout(timer);
  }, [asked]);
  const ask = () => {
    setAsked(true);
    askForKeys().catch(() => undefined);
  };
  return (
    <section className="float-card wide keys-access">
      <h2>{t("mac.keysTitle")}</h2>
      <p>{withKeycap(t("mac.keysBody"), "plain", shortcutLabel(hotkey))}</p>
      <ol>
        {STEPS.map((step) => (
          <li key={step}>{t(step)}</li>
        ))}
      </ol>
      <p className="muted" role="status">
        {late ? t("mac.keysLate") : asked ? t("mac.keysWaiting") : " "}
      </p>
      <div className="float-actions">
        {late && (
          <button
            type="button"
            className="btn"
            onClick={() => {
              keepStep("key");
              void openAgain();
            }}
          >
            {t("mac.openAgain")}
          </button>
        )}
        <button
          type="button"
          className="btn"
          onClick={() => {
            setAsked(true);
            void openKeysSettings();
          }}
        >
          {t("setup.micOpenSettings")}
        </button>
        <button type="button" className="btn solid" onClick={ask}>
          {t("mac.keysAsk")}
        </button>
      </div>
    </section>
  );
}

/** What stands in the way on this Mac, the worst first; nothing when all is well. */
export function accessProblem(access: SystemAccess | null): "misplaced" | "keys" | "mic" | null {
  if (access === null) return null;
  if (access.misplaced) return "misplaced";
  if (!access.keys) return "keys";
  // Not asked yet is no problem: the first dictation asks.
  return access.mic === "blocked" ? "mic" : null;
}

const NOTICES = { misplaced: "mac.misplaced", keys: "mac.keysMissing", mic: "mac.micBlocked" } as const;

/** On the first page, for whoever is past the setup: an update can cost a permission. */
export function AccessNotice({ only }: { only?: "misplaced" }) {
  const t = useT();
  const problem = accessProblem(useSystemAccess());
  if (problem === null || (only && problem !== only)) return null;
  return (
    <div className="problem access-notice" role="alert">
      <p>{t(NOTICES[problem])}</p>
      {problem === "keys" && (
        <button type="button" className="btn" onClick={() => void askForKeys()}>
          {t("mac.keysAsk")}
        </button>
      )}
      {problem !== "misplaced" && (
        <button type="button" className="btn" onClick={() => void (problem === "keys" ? openKeysSettings() : openMicSettings())}>
          {t("setup.micOpenSettings")}
        </button>
      )}
    </div>
  );
}
