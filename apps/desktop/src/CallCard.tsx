import { useEffect, useState } from "react";
import { type CallCard as Card, type Settings, callCard, callCardAccept, callCardClose, copyText, settings } from "./api";
import { BarCard, useFold } from "./BarCard";
import { type MessageKey, translator } from "./i18n";
import { startProblem } from "./meetings";

/** Long enough to notice in the middle of a call; after that it is in the way. */
const GONE_AFTER_MS = 20_000;
/** A reminder is of use until the meeting begins, and nobody is in a call yet. */
const SOON_GONE_AFTER_MS = 75_000;
/** The meeting has begun, and its clock is under the card. */
const STARTED_GONE_AFTER_MS = 12_000;
const COPIED_MS = 1_100;

const goneAfter = (kind: Card["kind"]) => (kind === "soon" ? SOON_GONE_AFTER_MS : kind === "started" ? STARTED_GONE_AFTER_MS : GONE_AFTER_MS);

/** What there is to say about a call, out of the bar. */
export function CallCard() {
  const [card, setCard] = useState<Card | null>(null);
  const [current, setCurrent] = useState<Settings | null>(null);
  const [busy, setBusy] = useState(false);
  const [held, setHeld] = useState(false);
  const [problem, setProblem] = useState<MessageKey | null>(null);
  const [copied, setCopied] = useState(false);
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
    const timer = setTimeout(fold, goneAfter(card.kind));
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
  // The others hear nothing of the recording: whoever records is asked to tell them.
  const tell = () =>
    void copyText(t("kotib.consentMessage")).then(
      () => {
        setCopied(true);
        setTimeout(fold, COPIED_MS);
      },
      () => setProblem("history.actionFailed"),
    );
  const says: Record<Card["kind"], { first: string; second?: string | null; button?: MessageKey }> = {
    began: { first: card.title || t("kotib.callBegan"), second: card.title ? t("kotib.callBegan") : card.app, button: "kotib.callWrite" },
    over: { first: t("kotib.callOver"), second: t("kotib.callKept"), button: "kotib.callOpen" },
    soon: { first: card.title || t("kotib.untitled"), second: t("kotib.soon"), button: card.canJoin ? "calendar.join" : undefined },
    started: { first: t("kotib.consent"), button: copied ? "files.copied" : "kotib.consentCopy" },
    failed: { first: t(startProblem(card.problem)) },
  };
  const { first, second, button } = says[card.kind];
  return (
    <BarCard className="line" role="alert" folding={folding} closeLabel={t("kotib.callClose")} onClose={fold} onMouseEnter={() => setHeld(true)} onMouseLeave={() => setHeld(false)}>
      <div>
        {problem || !second ? (
          <p>{problem ? t(problem) : first}</p>
        ) : (
          <>
            <strong title={first}>{first}</strong>
            <span>{second}</span>
          </>
        )}
      </div>
      {button && (
        <button type="button" className="bar-card-button" disabled={busy || copied} onClick={card.kind === "started" ? tell : () => void accept()}>
          {t(busy && card.kind !== "soon" ? "kotib.starting" : button)}
        </button>
      )}
    </BarCard>
  );
}
