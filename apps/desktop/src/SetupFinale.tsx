import { ArrowRight, Check, Copy, Gift, Link as LinkIcon, Megaphone, RotateCcw, Sparkles, X } from "lucide-react";
import { useContext, useEffect, useMemo, useRef, useState } from "react";
import { type Account, type Referral, copyText } from "./api";
import { Art } from "./Art";
import { formatDate, formatDecimal, formatNumber } from "./format";
import { LocaleContext, useT } from "./i18n";
import { withEmphasis } from "./Keycap";
import { correctLength, hoursSaved, timesFaster, typingRate } from "./setup-flow";
import { NextButton, Split, type StepProps } from "./SetupAbout";

const TYPING_TEST_SECONDS = 30;
const COUNT_UP_MS = 900;
const COPIED_MS = 2000;
const DIAL_TICKS = 53;
/** Where the scale ends, unless someone speaks or types faster still. */
const DIAL_TOP = 200;
const DIAL_WAIT_MS = 650;
const DIAL_MS = 1400;

/** A number that runs up to its value, and from the last one to the next when that changes. */
export function useCountUp(value: number, wait = 0, lasts = COUNT_UP_MS): number {
  const [shown, setShown] = useState(0);
  const from = useRef(0);
  useEffect(() => {
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) return setShown(value);
    const start = performance.now() + wait;
    const first = from.current;
    let frame = 0;
    const step = (now: number) => {
      const part = Math.min(Math.max((now - start) / lasts, 0), 1);
      from.current = Math.round(first + (value - first) * (1 - (1 - part) ** 3));
      setShown(from.current);
      if (part < 1) frame = requestAnimationFrame(step);
    };
    frame = requestAnimationFrame(step);
    return () => cancelAnimationFrame(frame);
  }, [value, wait, lasts]);
  return shown;
}

/** How fast this person speaks, on a dial: light up to where typing gets, and in clay from there on. */
function SpeedDial({ speaking, typing }: { speaking: number; typing: number }) {
  const t = useT();
  const shown = useCountUp(speaking, DIAL_WAIT_MS, DIAL_MS);
  const fastest = Math.max(speaking, typing);
  const top = Math.max(DIAL_TOP, fastest * 1.15);
  return (
    <svg className="dial" viewBox="0 0 320 168" fill="none" aria-hidden="true">
      {Array.from({ length: DIAL_TICKS }, (_, index) => {
        const part = index / (DIAL_TICKS - 1);
        const rate = part * top;
        // Each lights just as the number in the middle, which slows down in the same way, passes it.
        const delay = DIAL_WAIT_MS + DIAL_MS * (1 - Math.cbrt(1 - Math.min(rate / fastest, 1)));
        return (
          <path
            key={index}
            d="M160 8 v19"
            transform={`rotate(${part * 180 - 90} 160 158)`}
            className={rate <= typing ? "typing" : rate <= speaking ? "speaking" : undefined}
            style={rate <= fastest ? { animationDelay: `${Math.round(delay)}ms` } : undefined}
          />
        );
      })}
      <text x={160} y={126}>
        {shown}
      </text>
      <text x={160} y={150} className="unit">
        {t("setup.resultUnit", { count: "" }).trim()}
      </text>
    </svg>
  );
}

interface ResultProps extends StepProps {
  speaking: number;
  typing: number;
  /** Whether each came from this person or is only what is typical. The label has to say which. */
  spokeForReal: boolean;
  typedForReal: boolean;
}

export function ResultStep({ nav, onNext, speaking, typing, spokeForReal, typedForReal }: ResultProps) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const longest = Math.max(speaking, typing);
  const bar = (rate: number) => ({ "--share": `${Math.max((rate / longest) * 100, 24)}%` }) as React.CSSProperties;
  return (
    <div className="setup-body night">
      {nav}
      <div className="night-inner result">
        <h1>{t("setup.resultTitle")}</h1>
        <p className="kicker">
          {t("setup.resultKicker")}
          <svg className="swoop" viewBox="0 0 330 110" fill="none" aria-hidden="true">
            <path className="draw" pathLength={1} d="M4 22 C70 -8 118 10 128 66 C131 88 106 88 112 68 C126 28 220 22 296 78" />
            <path className="swoop-tip" d="M276 78 L298 80 L294 58" />
          </svg>
        </p>
        <div className="speeds">
          <div className="speed">
            <label>{t(typedForReal ? "setup.resultTypingYours" : "setup.resultTyping")}</label>
            <span style={bar(typing)}>{t("setup.resultUnit", { count: typing })}</span>
          </div>
          <div className="speed you">
            <label>{t(spokeForReal ? "setup.resultVoice" : "setup.resultVoiceTypical")}</label>
            <span style={bar(speaking)}>{t("setup.resultUnit", { count: speaking })}</span>
          </div>
        </div>
        <div className="times">
          <SpeedDial speaking={speaking} typing={typing} />
          <strong>{withEmphasis(t("setup.resultTimes", { times: formatDecimal(timesFaster(speaking, typing), locale) }))}</strong>
          <span>{t("setup.resultThan")}</span>
        </div>
        <NextButton onNext={onNext} />
      </div>
    </div>
  );
}

interface SavingsProps extends StepProps {
  speaking: number;
  typing: number;
  onMeasured: (rate: number) => void;
}

export function SavingsStep({ nav, onNext, speaking, typing, onMeasured }: SavingsProps) {
  const t = useT();
  const [hours, setHours] = useState(4);
  const [racing, setRacing] = useState(false);
  const saved = useCountUp(hoursSaved(hours, speaking, typing));
  return (
    <div className="setup-body night">
      {nav}
      <div className="night-inner savings">
        <p className="kicker">{t("setup.savingKicker")}</p>
        <h1 className="saved">{withEmphasis(t("setup.savingHours", { hours: saved }))}</h1>
        <label htmlFor="typing-hours">{t("setup.savingCaption")}</label>
        <input id="typing-hours" type="range" min={1} max={12} step={1} value={hours} style={{ "--filled": `${((hours - 1) / 11) * 100}%` } as React.CSSProperties} onChange={(event) => setHours(Number(event.target.value))} />
        <p className="hours">{t("setup.savingDay", { hours })}</p>
        <button type="button" className="try-typing" onClick={() => setRacing(true)}>
          {t("setup.savingTry")}
          <span>
            <ArrowRight size={13} strokeWidth={1.8} />
          </span>
        </button>
        <NextButton onNext={onNext} />
      </div>
      {racing && (
        <TypingRace
          speaking={speaking}
          onClose={() => setRacing(false)}
          onMeasured={(rate) => {
            onMeasured(rate);
            setRacing(false);
          }}
        />
      )}
    </div>
  );
}

interface TypingRaceProps {
  speaking: number;
  onClose: () => void;
  onMeasured: (rate: number) => void;
}

/** "Can you type faster than you dictate?", with the hard letters of Uzbek in the way. */
function TypingRace({ speaking, onClose, onMeasured }: TypingRaceProps) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const sample = t("setup.typingText");
  const [typed, setTyped] = useState("");
  const [left, setLeft] = useState(TYPING_TEST_SECONDS);
  const [running, setRunning] = useState(false);
  const field = useRef<HTMLTextAreaElement>(null);
  const done = left === 0;

  useEffect(() => {
    if (!running || done) return;
    const timer = setInterval(() => setLeft((now) => Math.max(now - 1, 0)), 1000);
    return () => clearInterval(timer);
  }, [running, done]);

  const again = () => {
    setTyped("");
    setLeft(TYPING_TEST_SECONDS);
    setRunning(false);
    requestAnimationFrame(() => field.current?.focus());
  };

  const good = correctLength(typed, sample);
  const rate = typingRate(typed, sample, Math.max(TYPING_TEST_SECONDS - left, 1));

  return (
    <div className="scrim" role="dialog" aria-modal="true" aria-label={t("setup.typingTitle").replaceAll("*", "")}>
      <div className="typing">
        <button type="button" className="icon-btn" aria-label={t("window.close")} onClick={onClose}>
          <X size={15} strokeWidth={1.6} />
        </button>
        <h2>{withEmphasis(t("setup.typingTitle"))}</h2>
        <div className="typing-text" lang={locale} onClick={() => field.current?.focus()}>
          <span className="typed">{sample.slice(0, good)}</span>
          {typed.length > good && <span className="wrong">{sample.slice(good, typed.length)}</span>}
          <span className="caret" />
          {sample.slice(Math.max(good, typed.length))}
          <textarea
            ref={field}
            aria-label={sample}
            autoFocus
            spellCheck={false}
            disabled={done}
            value={typed}
            onChange={(event) => {
              if (!running) setRunning(true);
              setTyped(event.target.value);
            }}
          />
        </div>
        <div className="typing-stats">
          <div>
            <strong>{formatNumber(running || done ? rate : speaking)}</strong>
            <span>{t(running || done ? "setup.typingYours" : "setup.typingSpeaking")}</span>
          </div>
          <div>
            <strong>{left}</strong>
            <span>{t("setup.typingSeconds")}</span>
          </div>
        </div>
        <div className="typing-actions">
          <button type="button" className="btn solid" disabled={!done || rate === 0} onClick={() => onMeasured(rate)}>
            {t("setup.typingRecalc")}
          </button>
          <button type="button" className="btn link" onClick={again}>
            <RotateCcw size={13} strokeWidth={1.6} />
            {t("setup.typingAgain")}
          </button>
        </div>
      </div>
    </div>
  );
}

const CONFETTI = 34;

/** Thrown once, over everything and in the way of nothing. */
export function Confetti() {
  const pieces = useMemo(
    () =>
      Array.from({ length: CONFETTI }, () => ({
        "--x": `${Math.random() * 100}%`,
        "--drift": `${Math.round(Math.random() * 160 - 80)}px`,
        "--spin": `${Math.round(Math.random() * 900 - 450)}deg`,
        "--size": `${Math.round(8 + Math.random() * 12)}px`,
        "--delay": `${Math.round(Math.random() * 500)}ms`,
        "--fall": `${Math.round(1900 + Math.random() * 1500)}ms`,
      }) as React.CSSProperties),
    [],
  );
  return (
    <div className="confetti" aria-hidden="true">
      {pieces.map((style, index) => (
        <i key={index} style={style} />
      ))}
    </div>
  );
}

export const Swoosh = () => (
  <svg className="swoosh" viewBox="0 0 560 220" preserveAspectRatio="none" fill="none" aria-hidden="true">
    <path className="draw" pathLength={1} d="M-10 200 C90 90 180 40 290 70 C400 100 450 170 510 130 C548 104 560 50 575 -10" />
  </svg>
);

const titled = (plan: string) => plan.charAt(0).toUpperCase() + plan.slice(1);

/**
 * What this person has from now on. On Free that is dictation on the computer itself, which counts no
 * words; whoever has a plan sees that plan. Nothing is said here that the account does not have.
 */
export function PlanStep({ nav, onNext, account, onDevice }: StepProps & { account: Account | null; onDevice: boolean }) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const paid = account !== null && account.plan !== "free";
  const plan = titled(account?.plan ?? "free");
  const words = account?.limitWords ?? null;
  const unlimited = onDevice || words === null;
  return (
    <>
      <Split
        nav={nav}
        bold
        title={withEmphasis(paid ? t("ready.paidTitle", { plan }) : t("ready.title"))}
        lead={paid ? t("ready.paidBody", { plan }) : unlimited ? t("ready.device") : t("ready.words", { count: formatNumber(words) })}
        footer={<NextButton label={t("ready.great")} onNext={onNext} />}
        picture={
          <div className="plan-banner">
            <Swoosh />
            <div className="brand-line">
              <Art name="logo.png" />
              Yozma
              {paid && <span>{plan}</span>}
            </div>
            <p>{paid && account.planUntil ? t("ready.until", { date: formatDate(account.planUntil, locale) }) : unlimited ? t("ready.noLimit") : t("ready.words", { count: formatNumber(words) })}</p>
            {!paid && <small>{t("ready.more")}</small>}
          </div>
        }
      >
        {!paid && <span className="ask-badge">{t("ready.badge")}</span>}
      </Split>
      <Confetti />
    </>
  );
}

export function ShareStep({ nav, onNext, info }: StepProps & { info: Referral }) {
  const t = useT();
  const [copied, setCopied] = useState(false);
  const percent = info.discount?.percent ?? 30;
  const reward =
    info.mode === "discount"
      ? { title: t("share.titleDiscount", { percent }), friend: t("share.buys"), get: t("share.getDiscount", { percent }), card: `−${percent}%` }
      : info.mode === "words"
        ? { title: t("share.titleWords", { words: info.rewardWords }), friend: t("share.starts"), get: t("share.getWords", { words: info.rewardWords }), card: `+${info.rewardWords}` }
        : { title: t("share.titleTrial", { days: info.trial.days }), friend: t("share.starts"), get: t("share.getTrial", { friends: info.trial.friends, days: info.trial.days }), card: "Pro" };

  const copy = async () => {
    try {
      await copyText(info.link);
      setCopied(true);
      setTimeout(() => setCopied(false), COPIED_MS);
    } catch {
      setCopied(false);
    }
  };

  return (
    <Split
      nav={nav}
      title={withEmphasis(reward.title)}
      footer={<NextButton label={t("try.open")} onNext={onNext} />}
      picture={
        <div className="gift-card" aria-hidden="true">
          <Swoosh />
          <div className="brand-line">
            <Art name="logo.png" />
            Yozma
          </div>
          <strong>{reward.card}</strong>
        </div>
      }
    >
      <h2 className="share-how">{t("share.how")}</h2>
      <ol className="share-steps">
        <li>
          <Megaphone size={17} strokeWidth={1.6} />
          {t("share.step")}
        </li>
        <li>
          <Sparkles size={17} strokeWidth={1.6} />
          {reward.friend}
        </li>
        <li>
          <Gift size={17} strokeWidth={1.6} />
          {reward.get}
        </li>
      </ol>
      <h2 className="share-how">{t("share.link")}</h2>
      <div className="share-link">
        <LinkIcon size={14} strokeWidth={1.7} />
        <span title={info.link}>{info.link.replace(/^https?:\/\//, "")}</span>
        <button type="button" className="btn" onClick={() => void copy()}>
          {copied ? <Check size={13} strokeWidth={2} /> : <Copy size={13} strokeWidth={1.7} />}
          {t(copied ? "invite.copied" : "invite.copy")}
        </button>
      </div>
    </Split>
  );
}
