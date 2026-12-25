import { NotebookPen, RotateCcw, Send, SendHorizontal } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { type MicLevel, type Session, micLevel, openMicSettings, recentSessions } from "./api";
import { Art } from "./Art";
import { withEmphasis, withKeycap } from "./Keycap";
import { type Locale, useT } from "./i18n";
import { type SpeechLanguage, firstTry, isClean, micProblem } from "./setup-flow";
import type { StepProps } from "./SetupAbout";
import { IS_MAC, shortcutLabel } from "./shortcut";

const LEVEL_MS = 120;
const SESSION_MS = 400;
/** The text typed into the field gets there first, wherever it is typed. */
const FILL_AFTER_MS = 400;
const ANSWER_MS = 1300;

/** What to say, in the language the model hears, whatever language the screens are in. */
const SAMPLES: Record<SpeechLanguage, Record<"message" | "email" | "list", [string, string]>> = {
  uz: {
    message: ["Yaxşi, rahmat! Özingçi?", "Яхши, раҳмат! Ўзингчи?"],
    email: ["Eee, salom Bobur! Ertaga uçraşamizmi? Menga soat törtda qulay. Rahmat.", "Эээ, салом Бобур! Эртага учрашамизми? Менга соат тўртда қулай. Раҳмат."],
    list: ["Bozordan olib kelaman: non, sabzi, qatiq.", "Бозордан олиб келаман: нон, сабзи, қатиқ."],
  },
  ru: {
    message: ["Хорошо, спасибо! А у тебя?", "Хорошо, спасибо! А у тебя?"],
    email: ["Эээ, привет, Бобур! Увидимся завтра? Мне удобно в четыре. Спасибо.", "Эээ, привет, Бобур! Увидимся завтра? Мне удобно в четыре. Спасибо."],
    list: ["Куплю на рынке: хлеб, морковь, кефир.", "Куплю на рынке: хлеб, морковь, кефир."],
  },
};

const sample = (kind: "message" | "email" | "list", language: SpeechLanguage, locale: Locale) => SAMPLES[language][kind][locale === "uz-Cyrl" ? 1 : 0];

interface LearnProps extends StepProps {
  hotkey: string;
  language: SpeechLanguage;
  locale: Locale;
  said: Session | null;
  onSaid: (session: Session | null) => void;
}

/** Real dictations, watched from the page: whether one is being said, and what came of it. */
function useDictation(said: Session | null, onSaid: (session: Session | null) => void) {
  const [listening, setListening] = useState<MicLevel["listening"]>("no");
  const [heard, setHeard] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const since = useRef(Date.now());

  useEffect(() => {
    if (said) return setListening("no");
    const levels = setInterval(() => {
      void micLevel().then((now) => {
        setListening(now.listening);
        if (now.listening === "no") return;
        setHeard(true);
        setFailure(null);
      }, () => undefined);
    }, LEVEL_MS);
    const results = setInterval(() => {
      void recentSessions().then((sessions) => {
        const now = firstTry(sessions, since.current);
        if (now.said) return onSaid(now.said);
        setFailure(now.failure);
        if (now.failure) setHeard(false);
      }, () => undefined);
    }, SESSION_MS);
    return () => {
      clearInterval(levels);
      clearInterval(results);
    };
  }, [said, onSaid]);

  const again = () => {
    since.current = Date.now();
    setHeard(false);
    setFailure(null);
    onSaid(null);
  };
  return { listening, heard, failure, again };
}

/** The field's text. Where typing is not allowed it comes through the history and not into the field. */
function useFieldText(said: Session | null) {
  const [text, setText] = useState(said?.text ?? "");
  useEffect(() => {
    if (!said?.text) return;
    const words = said.text;
    const timer = setTimeout(() => setText((now) => (now === "" ? words : now)), FILL_AFTER_MS);
    return () => clearTimeout(timer);
  }, [said]);
  return [text, setText] as const;
}

function Failure({ code }: { code: string | null }) {
  const t = useT();
  if (code === null) return null;
  const problem = code.startsWith("MIC_") ? micProblem(code) : null;
  return (
    <div className="learn-problem" role="alert">
      <p>{t(problem === "missing" ? "setup.micMissing" : problem === "busy" ? "setup.micBusy" : problem ? (IS_MAC ? "mac.micBlocked" : "setup.micDenied") : "setup.practiceFailed")}</p>
      {problem && problem !== "missing" && problem !== "busy" && (
        <button type="button" className="btn" onClick={() => void openMicSettings()}>
          {t("setup.micOpenSettings")}
        </button>
      )}
    </div>
  );
}

/** A word of praise, stuck on the card a little askew. */
const Sticker = ({ children, side }: { children: React.ReactNode; side: "left" | "right" }) => <span className={`sticker ${side}`}>{children}</span>;

interface StageProps {
  nav: React.ReactNode;
  title: string;
  lead?: React.ReactNode;
  failure: string | null;
  children: React.ReactNode;
  actions: React.ReactNode;
}

function Stage({ nav, title, lead, failure, children, actions }: StageProps) {
  return (
    <div className="setup-body floor">
      {nav}
      <div className="floor-inner learn">
        <h1>{withEmphasis(title)}</h1>
        <p className="lead">{lead ?? " "}</p>
        {children}
        <Failure code={failure} />
        <div className="learn-actions">{actions}</div>
      </div>
    </div>
  );
}

function AfterActions({ onAgain, onNext }: { onAgain: () => void; onNext: () => void }) {
  const t = useT();
  return (
    <>
      <button type="button" className="btn big" onClick={onAgain}>
        <RotateCcw size={13} strokeWidth={1.8} />
        {t("try.again")}
      </button>
      <button type="button" className="btn solid big" data-action="next" onClick={onNext}>
        {t("setup.next")}
      </button>
    </>
  );
}

const PressHere = () => {
  const t = useT();
  return <p className="press-here">{t("learn.click")}</p>;
};

/** Hold the key and answer a message. Sending it is part of the lesson: the text is an ordinary one. */
export function MessageStep({ nav, hotkey, language, locale, said, onSaid, onNext }: LearnProps) {
  const t = useT();
  const { failure } = useDictation(said, onSaid);
  const [text, setText] = useFieldText(said);
  const [sent, setSent] = useState<string | null>(null);
  const [answered, setAnswered] = useState(false);
  const [entered, setEntered] = useState(false);
  const field = useRef<HTMLTextAreaElement>(null);
  const log = useRef<HTMLDivElement>(null);
  const label = shortcutLabel(hotkey);

  useEffect(() => {
    if (sent === null) return;
    const timer = setTimeout(() => setAnswered(true), ANSWER_MS);
    return () => clearTimeout(timer);
  }, [sent]);
  useEffect(() => {
    // In braces: newer engines answer a scroll with a promise, which React would take for a clean-up.
    log.current?.scrollTo({ top: log.current.scrollHeight, behavior: "smooth" });
  }, [sent, answered]);

  const send = () => {
    if (text.trim() === "" || sent !== null) return;
    setSent(text.trim());
    setText("");
  };

  return (
    <Stage
      nav={nav}
      title={t("setup.practiceTitle")}
      lead={sent === null && !said ? t("learn.example", { text: `“${sample("message", language, locale)}”` }) : undefined}
      failure={failure}
      actions={
        answered && (
          <button type="button" className="btn solid big" data-action="next" onClick={onNext}>
            {t("setup.next")}
          </button>
        )
      }
    >
      {/* An ordinary field in an ordinary window: this is a real dictation, not a pretend one. */}
      <section className="app-card chat" onClick={() => field.current?.focus()}>
        <div className="app-card-head">
          <Send size={15} strokeWidth={1.8} />
          Telegram
        </div>
        <div className="chat-log" ref={log} aria-live="polite">
          <div className="chat-line">
            <span className="avatar">
              <Art name="avatar-aziza.png" />
            </span>
            <p>
              <b>{t("setup.practiceFrom")}</b>
              {t("setup.practiceAsk")}
            </p>
          </div>
          {sent !== null && (
            <>
              <div className="chat-line">
                <span className="avatar you">
                  <Art name="logo.png" />
                </span>
                <p>
                  <b>{t("learn.you")}</b>
                  {sent}
                </p>
              </div>
              <div className="chat-line">
                <span className="avatar">
                  <Art name="avatar-aziza.png" />
                </span>
                <p>
                  <b>{t("setup.practiceFrom")}</b>
                  {answered ? (
                    t("learn.reply")
                  ) : (
                    <span className="typing-dots" aria-hidden="true">
                      <i />
                      <i />
                      <i />
                    </span>
                  )}
                </p>
              </div>
            </>
          )}
        </div>
        <div className={entered ? "chat-field" : "chat-field calls"}>
          <textarea
            ref={field}
            aria-label={t("setup.practicePlaceholder")}
            value={text}
            onFocus={() => setEntered(true)}
            onChange={(event) => setText(event.target.value)}
            onKeyDown={(event) => {
              if (event.key !== "Enter" || event.shiftKey) return;
              event.preventDefault();
              send();
            }}
          />
          {text === "" && sent === null && (entered ? <p className="field-hint">{withKeycap(t("setup.practiceHint"), "plain", label)}</p> : <PressHere />)}
          <button type="button" className={text === "" ? "chat-send" : "chat-send ready"} aria-label={t("learn.send")} disabled={text.trim() === ""} onClick={send}>
            <SendHorizontal size={16} strokeWidth={1.8} />
          </button>
        </div>
        {text !== "" && said && <Sticker side="right">{t("learn.well")}</Sticker>}
      </section>
    </Stage>
  );
}

/** Press twice, talk with both hands free, press once more. */
export function EmailStep({ nav, hotkey, language, locale, said, onSaid, onNext }: LearnProps) {
  const t = useT();
  const { heard, failure, again } = useDictation(said, onSaid);
  const [text, setText] = useFieldText(said);
  const [entered, setEntered] = useState(false);
  const field = useRef<HTMLTextAreaElement>(null);
  const label = shortcutLabel(hotkey);
  const cleaned = said?.original != null && !isClean(said.original) && isClean(said.text ?? "");

  const retry = () => {
    setText("");
    again();
    field.current?.focus();
  };

  return (
    <Stage nav={nav} title={t("setup.handsTitle")} lead={t("learn.mailLead")} failure={failure} actions={said && <AfterActions onAgain={retry} onNext={onNext} />}>
      <section className="app-card" onClick={() => field.current?.focus()}>
        <div className="app-card-head">Email</div>
        <div className="mail-line">
          {t("setup.handsTo")} <span>{t("setup.handsToName")}</span>
        </div>
        <div className="mail-line">
          {t("setup.handsSubject")} <span>{t("setup.handsSubjectText")}</span>
        </div>
        <div className={entered ? "big-field" : "big-field calls"}>
          <textarea ref={field} aria-label={t("setup.handsSubject")} value={text} onFocus={() => setEntered(true)} onChange={(event) => setText(event.target.value)} />
          {text === "" &&
            (!entered && !heard ? (
              <PressHere />
            ) : heard ? (
              <div className="field-guide" key="say">
                <b>{t("learn.nowSay")}</b>
                <em>“{sample("email", language, locale)}”</em>
                <b>{withKeycap(t("learn.finish"), "plain", label)}</b>
              </div>
            ) : (
              <div className="tap-twice" key="tap">
                <b>{t("setup.handsTap")}</b>
                <span className="big-key tapping">{label}</span>
                <span className="tap-dots" aria-hidden="true">
                  <i />
                  <i />
                </span>
              </div>
            ))}
        </div>
        {said && text !== "" && (
          <>
            {said.handsFree && <Sticker side="left">{t("learn.handsFree")}</Sticker>}
            {cleaned ? <Sticker side="right">{t("learn.clean")}</Sticker> : !said.handsFree && <Sticker side="right">{t("learn.well")}</Sticker>}
          </>
        )}
      </section>
    </Stage>
  );
}

/** The same key, almost without a voice: for an office, or a sleeping house. */
export function ListStep({ nav, hotkey, language, locale, said, onSaid, onNext }: LearnProps) {
  const t = useT();
  const { heard, failure, again } = useDictation(said, onSaid);
  const [text, setText] = useFieldText(said);
  const [entered, setEntered] = useState(false);
  const field = useRef<HTMLTextAreaElement>(null);
  const label = shortcutLabel(hotkey);

  const retry = () => {
    setText("");
    again();
    field.current?.focus();
  };

  return (
    <Stage nav={nav} title={t("learn.listTitle")} lead={t("learn.listLead")} failure={failure} actions={said && <AfterActions onAgain={retry} onNext={onNext} />}>
      <section className="app-card" onClick={() => field.current?.focus()}>
        <div className="app-card-head">
          <NotebookPen size={15} strokeWidth={1.8} />
          {t("nav.notes")}
        </div>
        <h2 className="note-name">{t("learn.listName")}</h2>
        <div className={entered ? "big-field" : "big-field calls"}>
          <textarea ref={field} aria-label={t("learn.listName")} value={text} onFocus={() => setEntered(true)} onChange={(event) => setText(event.target.value)} />
          {text === "" &&
            (!entered && !heard ? (
              <PressHere />
            ) : (
              <div className="field-guide">
                <b>{withKeycap(t("learn.listHint"), "plain", label)}</b>
                <em>“{sample("list", language, locale)}”</em>
                {heard && <b className="late">{withKeycap(t("learn.release"), "plain", label)}</b>}
              </div>
            ))}
        </div>
        {said && text !== "" && <Sticker side="right">{t("learn.noted")}</Sticker>}
      </section>
    </Stage>
  );
}
