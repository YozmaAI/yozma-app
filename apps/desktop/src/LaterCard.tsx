import { useEffect, useMemo, useState } from "react";
import { type Session, type Settings, account, openLegalPage, setVoiceDonation } from "./api";
import { withKeycap } from "./Keycap";
import { type MessageKey, useT } from "./i18n";
import { type Card, daysBetween, factsFrom, keepCards, nextCard, setupAt, shownCards, wantsTyping } from "./later";
import { shortcutLabel } from "./shortcut";
import { SOURCES, answer } from "./survey";
import { TypingDialog, askLabel, autoNote, useSystemAccess } from "./SystemAccess";
import { VOICE_CONSENT_VERSION } from "../../../packages/shared/src/plans";

const today = () => new Date().toDateString();

/** One question or tip on the first page, once Yozma has been used enough for it to make sense. */
export function LaterCard({ sessions, current, kotibNew, onKotib, onSettings }: { sessions: Session[]; current: Settings; kotibNew: boolean; onKotib: () => void; onSettings: () => void }) {
  const t = useT();
  const access = useSystemAccess();
  const [cards, setCards] = useState(shownCards);
  const [collecting, setCollecting] = useState(false);
  const [helping, setHelping] = useState(false);
  const facts = useMemo(() => factsFrom(sessions), [sessions]);

  // Asked of the server only when the answer could matter.
  const mayAskVoice = current.voice_donation !== "on" && !cards.seen.includes("voice") && facts.dictations >= 5;
  useEffect(() => {
    if (!mayAskVoice) return;
    let live = true;
    void account().then((profile) => live && setCollecting(profile.voiceDonationEnabled), () => undefined);
    return () => {
      live = false;
    };
  }, [mayAskVoice]);

  // Whoever had the text typed before is told of losing that by the notice above.
  const typing = wantsTyping() ? "all" : (access?.typing ?? "all");
  const next = nextCard({
    ...facts,
    daysSince: daysBetween(setupAt() ?? Date.now(), Date.now()),
    typing,
    voiceOpen: mayAskVoice && collecting,
    kotibNew,
    seen: cards.seen,
    shownToday: cards.day === today(),
  });
  useEffect(() => {
    if (next === null) return;
    const shown = { seen: [...cards.seen, next], current: next, day: today() };
    keepCards(shown);
    setCards(shown);
  }, [next, cards.seen]);

  const close = () => {
    const closed = { ...cards, current: null };
    keepCards(closed);
    setCards(closed);
  };

  const card = cards.day === today() ? cards.current : null;
  if (card === null || (card === "typing" && typing !== "no") || (card === "voice" && current.voice_donation === "on") || (card === "kotib" && !kotibNew)) return null;
  return (
    <section className="later-card" aria-label={t(TITLES[card])}>
      <h2>{t(TITLES[card])}</h2>
      {card === "typing" && access && (
        <>
          <p>
            {t("later.typingBody")} {t(autoNote(access))}
          </p>
          <div className="later-actions">
            <button type="button" className="btn" onClick={close}>
              {t("later.no")}
            </button>
            <button type="button" className="btn solid" onClick={() => setHelping(true)}>
              {t(askLabel(access))}
            </button>
          </div>
          {helping && <TypingDialog access={access} onClose={() => setHelping(false)} />}
        </>
      )}
      {card === "kotib" && (
        <>
          <p>{t("kotibIntro.openBody")}</p>
          <div className="later-actions">
            <button type="button" className="btn solid" onClick={onKotib}>
              {t("kotibIntro.openGo")}
            </button>
          </div>
        </>
      )}
      {card === "voice" && <VoiceQuestion onClose={close} onAgreed={onSettings} />}
      {card === "handsFree" && (
        <>
          <p>{withKeycap(t("later.handsBody"), "plain", shortcutLabel(current.hotkey))}</p>
          <div className="later-actions">
            <button type="button" className="btn" onClick={close}>
              {t("first.done")}
            </button>
          </div>
        </>
      )}
      {card === "source" && (
        <>
          <p>{t("about.lead")}</p>
          <div className="chips">
            {SOURCES.map((source) => (
              <button
                key={source}
                type="button"
                className="chip"
                onClick={() => {
                  answer({ source });
                  close();
                }}
              >
                {t(`about.source.${source}`)}
              </button>
            ))}
          </div>
          <div className="later-actions">
            <button type="button" className="btn link" onClick={close}>
              {t("about.skip")}
            </button>
          </div>
        </>
      )}
    </section>
  );
}

const TITLES: Record<Card, MessageKey> = { kotib: "kotibIntro.openTitle", typing: "later.typingTitle", voice: "donate.title", handsFree: "later.handsTitle", source: "about.sourceTitle" };

/**
 * The voice donation question, asked once. Nothing is collected unless "I agree" is pressed;
 * "Not now" goes on with nothing sent, and the switch stays in Settings either way.
 */
function VoiceQuestion({ onClose, onAgreed }: { onClose: () => void; onAgreed: () => void }) {
  const t = useT();
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState(false);

  const agree = async () => {
    setBusy(true);
    try {
      await setVoiceDonation(true, VOICE_CONSENT_VERSION);
      onAgreed();
      onClose();
    } catch {
      setProblem(true);
      setBusy(false);
    }
  };

  return (
    <>
      <p>{t("donate.setupLead")}</p>
      <ul className="donate-points">
        <li>{t("donate.what")}</li>
        <li>{t("donate.why")}</li>
        <li>{t("donate.where")}</li>
        <li>{t("donate.controlSetup")}</li>
      </ul>
      <button type="button" className="btn link" onClick={() => void openLegalPage("privacy")}>
        {t("setup.readPrivacy")}
      </button>
      {problem && (
        <p className="problem" role="alert">
          {t("problem.donate")}
        </p>
      )}
      {/* The two look the same: neither answer is the expected one. */}
      <div className="later-actions even">
        <button type="button" className="btn outline" disabled={busy} onClick={onClose}>
          {t("donate.cancel")}
        </button>
        <button type="button" className="btn outline" disabled={busy} onClick={() => void agree()}>
          {t("donate.agree")}
        </button>
      </div>
    </>
  );
}
