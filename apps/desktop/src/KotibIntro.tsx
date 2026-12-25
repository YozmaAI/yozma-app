import { ArrowUp, Check, Copy, Mic, NotebookText, PhoneCall } from "lucide-react";
import { type CSSProperties, type ReactNode, useEffect, useState } from "react";
import { copyText } from "./api";
import { type MessageKey, useT } from "./i18n";
import { withKeycap } from "./Keycap";
import { IS_MAC, MEETING_KEYS } from "./shortcut";

const SEEN_KEY = "yozma.kotib-intro";
const COPIED_MS = 1500;

/** Whether the introduction was read here to its end, or passed over. */
export function introSeen(): boolean {
  try {
    return localStorage.getItem(SEEN_KEY) === "1";
  } catch {
    // Only a convenience: at worst it is offered once more.
    return true;
  }
}

function rememberIntro() {
  try {
    localStorage.setItem(SEEN_KEY, "1");
  } catch {
    // As above.
  }
}

/** Counts up each time a little scene should play again. Without motion it stays at its end. */
function useReplay(everyMs: number): number {
  const [round, setRound] = useState(0);
  useEffect(() => {
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const timer = setInterval(() => setRound((now) => now + 1), everyMs);
    return () => clearInterval(timer);
  }, [everyMs]);
  return round;
}

/** When something comes into its scene, in milliseconds. */
const at = (ms: number) => ({ "--at": `${ms}ms` }) as CSSProperties;

/** The bar as it is while a meeting is written down. */
function Clock({ time, from }: { time: string; from: number }) {
  return (
    <span className="mini-clock" style={at(from)}>
      <i />
      {time}
    </span>
  );
}

/** What is said comes up line by line, each with who said it. */
function TalkScene() {
  const t = useT();
  const round = useReplay(8_200);
  const lines: [who: "you" | "them", text: MessageKey][] = [
    ["you", "kotibIntro.line1"],
    ["them", "kotibIntro.line2"],
    ["you", "kotibIntro.line3"],
    ["them", "kotibIntro.line4"],
  ];
  return (
    <div className="intro-scene" key={round} aria-hidden="true">
      <div className="mini-page">
        {lines.map(([who, text], index) => (
          <p key={text} className={`mini-line ${who}`} style={at(400 + index * 1_150)}>
            <b>{who === "you" ? t("kotib.you") : t("kotibIntro.name")}</b>
            {t(text)}
          </p>
        ))}
      </div>
      <Clock time="12:34" from={0} />
    </div>
  );
}

/** The keys go down, and the bar becomes a clock. */
function StartScene() {
  const round = useReplay(5_600);
  const keys = IS_MAC ? ["⌥", "⇧", "K"] : ["Alt", "Shift", "K"];
  return (
    <div className="intro-scene start" key={round} aria-hidden="true">
      <div className="mini-keys">
        {keys.map((key, index) => (
          <kbd key={key} style={at(700 + index * 130)}>
            {key}
          </kbd>
        ))}
      </div>
      <div className="mini-desk">
        <span className="mini-idle" style={at(1_500)} />
        <Clock time="0:03" from={1_500} />
      </div>
    </div>
  );
}

/** A summary, and a question about the meeting with its answer. */
function SummaryScene() {
  const t = useT();
  const round = useReplay(9_000);
  return (
    <div className="intro-scene" key={round} aria-hidden="true">
      <div className="mini-page">
        <h3 style={at(300)}>{t("kotib.decisions")}</h3>
        <p className="mini-point" style={at(550)}>
          {t("kotibIntro.decision")}
          <em>2:14</em>
        </p>
        <h3 style={at(1_250)}>{t("kotib.nextSteps")}</h3>
        <p className="mini-point" style={at(1_500)}>
          {t("kotibIntro.nextStep")}
          <em>3:40</em>
        </p>
      </div>
      <p className="mini-ask" style={at(2_800)}>
        {t("kotibIntro.question")}
        <ArrowUp size={12} strokeWidth={2} />
      </p>
      <p className="mini-answer" style={at(4_000)}>
        {t("kotibIntro.answer")}
      </p>
    </div>
  );
}

/** The others are told, and one of them answers. */
function TellScene() {
  const t = useT();
  const round = useReplay(7_000);
  return (
    <div className="intro-scene tell" key={round} aria-hidden="true">
      <p className="mini-bubble mine" style={at(400)}>
        {t("kotib.consentMessage")}
      </p>
      <p className="mini-bubble" style={at(2_100)}>
        <b>{t("kotibIntro.name")}</b>
        {t("kotibIntro.reply")}
      </p>
    </div>
  );
}

const STEPS = ["what", "start", "summary", "tell"] as const;

/**
 * What Kotib is and how it is used, for whoever comes to its page the first time. Four short pages with
 * the things themselves moving beside the words; it can be read again from the page's own button.
 */
export function KotibIntro({ onDone }: { onDone: () => void }) {
  const t = useT();
  const [index, setIndex] = useState(0);
  const [copied, setCopied] = useState(false);
  const step = STEPS[index]!;
  const last = index === STEPS.length - 1;
  const done = () => {
    rememberIntro();
    onDone();
  };
  const copy = () =>
    void copyText(t("kotib.consentMessage")).then(
      () => {
        setCopied(true);
        setTimeout(() => setCopied(false), COPIED_MS);
      },
      () => setCopied(false),
    );

  const pages: Record<(typeof STEPS)[number], { body: ReactNode; scene: ReactNode }> = {
    what: { body: <p>{t("kotibIntro.whatBody")}</p>, scene: <TalkScene /> },
    start: {
      body: (
        <ul className="intro-ways">
          <li>
            <Mic size={16} strokeWidth={1.6} />
            <span>{withKeycap(t("kotibIntro.wayKeys"), "plain", MEETING_KEYS)}</span>
          </li>
          <li>
            <PhoneCall size={16} strokeWidth={1.6} />
            <span>{t("kotibIntro.wayCall")}</span>
          </li>
          <li>
            <NotebookText size={16} strokeWidth={1.6} />
            <span>{t("kotibIntro.wayPage")}</span>
          </li>
        </ul>
      ),
      scene: <StartScene />,
    },
    summary: { body: <p>{t("kotibIntro.summaryBody")}</p>, scene: <SummaryScene /> },
    tell: {
      body: (
        <>
          <p>{t("kotibIntro.tellBody")}</p>
          <button type="button" className="btn soft" onClick={copy}>
            {copied ? <Check size={13} strokeWidth={1.8} /> : <Copy size={13} strokeWidth={1.6} />}
            {t(copied ? "files.copied" : "kotib.consentCopy")}
          </button>
          <ul className="intro-facts">
            <li>{t("kotibIntro.factSound")}</li>
            <li>{t("kotibIntro.factText")}</li>
            {IS_MAC && <li>{t("kotibIntro.factMac")}</li>}
            <li>{t("kotibIntro.factTrial")}</li>
          </ul>
        </>
      ),
      scene: <TellScene />,
    },
  };

  return (
    <section className="kotib-intro" aria-label={t("kotibIntro.again")}>
      <div className="intro-words">
        <div className="intro-dots" role="img" aria-label={t("kotib.step", { n: index + 1, of: STEPS.length })}>
          {STEPS.map((one, place) => (
            <i key={one} className={place <= index ? "on" : undefined} />
          ))}
        </div>
        <div className="intro-page" key={step}>
          <h1>{t(`kotibIntro.${step}`)}</h1>
          {pages[step].body}
        </div>
        <div className="intro-actions">
          <button type="button" className="btn solid" data-action="next" onClick={() => (last ? done() : setIndex(index + 1))}>
            {t(last ? "kotibIntro.done" : "setup.next")}
          </button>
          {index > 0 && (
            <button type="button" className="btn" onClick={() => setIndex(index - 1)}>
              {t("setup.back")}
            </button>
          )}
          {!last && (
            <button type="button" className="btn link" onClick={done}>
              {t("about.skip")}
            </button>
          )}
        </div>
      </div>
      <div className="intro-stage">{pages[step].scene}</div>
    </section>
  );
}
