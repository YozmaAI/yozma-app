import { X } from "lucide-react";
import { useEffect, useState } from "react";
import { type CallCard as Card, type Settings, callCard, callCardAccept, callCardClose, settings } from "./api";
import { type MessageKey, translator } from "./i18n";
import { startProblem } from "./meetings";
import { applyTheme } from "./theme";

/** Long enough to notice in the middle of a call; after that it is in the way. */
const GONE_AFTER_MS = 20_000;
/** A reminder is of use until the meeting begins, and nobody is in a call yet. */
const SOON_GONE_AFTER_MS = 75_000;

/** The whole of the small window in the corner of the screen. */
export function CallCard() {
  const [card, setCard] = useState<Card | null>(null);
  const [current, setCurrent] = useState<Settings | null>(null);
  const [busy, setBusy] = useState(false);
  const [held, setHeld] = useState(false);
  const [problem, setProblem] = useState<MessageKey | null>(null);

  useEffect(() => {
    void Promise.all([callCard(), settings()]).then(
      ([found, chosen]) => {
        if (!found) return void callCardClose();
        applyTheme(chosen.theme);
        document.documentElement.lang = chosen.locale;
        setCurrent(chosen);
        setCard(found);
      },
      () => void callCardClose(),
    );
  }, []);

  useEffect(() => {
    if (!card || held || busy) return;
    const timer = setTimeout(() => void callCardClose(), card.kind === "soon" ? SOON_GONE_AFTER_MS : GONE_AFTER_MS);
    return () => clearTimeout(timer);
  }, [card, held, busy]);

  if (!card || !current) return null;
  const t = translator(current.locale);
  const accept = async () => {
    setBusy(true);
    setProblem(null);
    try {
      await callCardAccept();
    } catch (error) {
      setProblem(card.kind === "soon" ? "calendar.joinFailed" : startProblem(error));
      setBusy(false);
    }
  };
  const says = {
    began: { first: card.title || t("kotib.callBegan"), second: card.title ? t("kotib.callBegan") : card.app, button: "kotib.callWrite" },
    over: { first: t("kotib.callOver"), second: t("kotib.callKept"), button: "kotib.callOpen" },
    soon: { first: card.title || t("kotib.untitled"), second: t("kotib.soon"), button: "calendar.join" },
  } as const;
  const { first, second, button } = says[card.kind];
  return (
    <div className="call-card" role="alert" onMouseEnter={() => setHeld(true)} onMouseLeave={() => setHeld(false)}>
      <div>
        {problem ? (
          <p>{t(problem)}</p>
        ) : (
          <>
            <strong title={first}>{first}</strong>
            <span>{second}</span>
          </>
        )}
      </div>
      {(card.kind !== "soon" || card.canJoin) && (
        <button type="button" className="btn solid" disabled={busy} onClick={() => void accept()}>
          {t(busy && card.kind !== "soon" ? "kotib.starting" : button)}
        </button>
      )}
      <button type="button" className="call-card-close" aria-label={t("kotib.callClose")} onClick={() => void callCardClose()}>
        <X size={14} strokeWidth={1.6} />
      </button>
    </div>
  );
}
