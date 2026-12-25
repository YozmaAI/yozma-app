import { useEffect, useState } from "react";
import { type CallCard as Card, type Settings, callCard, callCardAccept, callCardClose, settings } from "./api";
import { BarCard, useFold } from "./BarCard";
import { type MessageKey, translator } from "./i18n";
import { startProblem } from "./meetings";

/** Long enough to notice in the middle of a call; after that it is in the way. */
const GONE_AFTER_MS = 20_000;
/** A reminder is of use until the meeting begins, and nobody is in a call yet. */
const SOON_GONE_AFTER_MS = 75_000;

/** What there is to say about a call, out of the bar. */
export function CallCard() {
  const [card, setCard] = useState<Card | null>(null);
  const [current, setCurrent] = useState<Settings | null>(null);
  const [busy, setBusy] = useState(false);
  const [held, setHeld] = useState(false);
  const [problem, setProblem] = useState<MessageKey | null>(null);
  const { folding, fold } = useFold(callCardClose);

  useEffect(() => {
    void Promise.all([callCard(), settings()]).then(
      ([found, chosen]) => {
        if (!found) return void callCardClose();
        document.documentElement.lang = chosen.locale;
        setCurrent(chosen);
        setCard(found);
      },
      () => void callCardClose(),
    );
  }, []);

  useEffect(() => {
    if (!card || held || busy) return;
    const timer = setTimeout(fold, card.kind === "soon" ? SOON_GONE_AFTER_MS : GONE_AFTER_MS);
    return () => clearTimeout(timer);
  }, [card, held, busy, fold]);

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
    <BarCard className="line" role="alert" folding={folding} closeLabel={t("kotib.callClose")} onClose={fold} onMouseEnter={() => setHeld(true)} onMouseLeave={() => setHeld(false)}>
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
        <button type="button" className="bar-card-button" disabled={busy} onClick={() => void accept()}>
          {t(busy && card.kind !== "soon" ? "kotib.starting" : button)}
        </button>
      )}
    </BarCard>
  );
}
