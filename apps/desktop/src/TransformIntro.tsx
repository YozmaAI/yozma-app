import { Check, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { type MessageKey, useT } from "./i18n";
import { TRANSFORM_KEYS, UNDO_KEYS } from "./shortcut";

type Stage = "intro" | "try" | "done";

const CHECKS: MessageKey[] = ["intro.check1", "intro.check2", "intro.check3", "intro.check4"];

function Keys({ keys }: { keys: string[] }) {
  return (
    <span className="intro-keys">
      {keys.map((key) => (
        <kbd key={key}>{key}</kbd>
      ))}
    </span>
  );
}

interface TransformIntroProps {
  onTurnOn: () => void;
  onClose: () => void;
}

/** Shows what a transform does, then lets someone do one for real in a box of its own. */
export function TransformIntro({ onTurnOn, onClose }: TransformIntroProps) {
  const t = useT();
  const [stage, setStage] = useState<Stage>("intro");
  const [text, setText] = useState("");
  const box = useRef<HTMLTextAreaElement>(null);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  // Already selected, so that the two keys are all that is left to do.
  useEffect(() => {
    if (stage !== "try") return;
    box.current?.focus();
    box.current?.select();
  }, [stage]);

  const start = () => {
    onTurnOn();
    setText(t("intro.sample"));
    setStage("try");
  };

  return (
    <div className="scrim" role="dialog" aria-modal="true" aria-label={t("intro.title")} onClick={(event) => event.target === event.currentTarget && onClose()}>
      <div className="sheet intro-sheet">
        <button type="button" className="icon-btn intro-close" aria-label={t("intro.close")} onClick={onClose}>
          <X size={15} strokeWidth={1.6} />
        </button>
        <div className="intro-dots" aria-hidden="true">
          <i className="on" />
          <i className={stage === "intro" ? "" : "on"} />
          <i className={stage === "done" ? "on" : ""} />
        </div>

        {stage === "intro" && (
          <div className="intro-stage" key="intro">
            <h1>{t("intro.title")}</h1>
            <div className="intro-cards">
              <article>
                <h3>{t("intro.original")}</h3>
                <p>{t("intro.originalText")}</p>
              </article>
              <article>
                <h3>{t("transforms.polish")}</h3>
                <span className="muted">{t("transforms.polishNote")}</span>
                <p>{t("intro.polishText")}</p>
              </article>
              <article>
                <h3>{t("transforms.formal")}</h3>
                <span className="muted">{t("transforms.formalNote")}</span>
                <p>{t("intro.formalText")}</p>
              </article>
            </div>
            <ul className="intro-checks">
              {CHECKS.map((check) => (
                <li key={check}>
                  <Check size={13} strokeWidth={2} />
                  {t(check)}
                </li>
              ))}
            </ul>
            <button type="button" className="btn solid big-action" onClick={start}>
              {t("transforms.tryIt")}
            </button>
          </div>
        )}

        {stage !== "intro" && (
          <div className="intro-stage" key="try">
            {stage === "try" ? (
              <h1>
                <mark>{t("intro.tryBefore")}</mark> <Keys keys={[...TRANSFORM_KEYS, "1"]} /> {t("intro.tryAfter")}
              </h1>
            ) : (
              <>
                <h1>
                  <em>{t("intro.doneTitle")}</em>
                </h1>
                <p className="intro-note">
                  {t("intro.doneBody")} <Keys keys={UNDO_KEYS} />
                </p>
              </>
            )}
            <textarea
              ref={box}
              className="intro-box"
              aria-label={t("intro.title")}
              spellCheck={false}
              value={text}
              onChange={(event) => {
                setText(event.target.value);
                // A transform puts its answer back by pasting. Typing is just someone typing.
                if ((event.nativeEvent as InputEvent).inputType === "insertFromPaste") setStage("done");
              }}
            />
            {stage === "try" ? (
              <button type="button" className="btn link" onClick={onClose}>
                {t("intro.skip")}
              </button>
            ) : (
              <button type="button" className="btn solid big-action" onClick={onClose}>
                {t("intro.finish")}
              </button>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
