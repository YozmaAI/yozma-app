import { ArrowUp, Check, Copy, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { MEETING_COMMANDS, type Meeting, type MeetingAnswer, type MeetingCommand, copyText, meetingAsk } from "./api";
import { clock } from "./files";
import { useT } from "./i18n";
import { COMMAND_NAMES, answerKey, askProblem } from "./meetings";
import { Reveal, type Seen, Waves, useFresh } from "./Reveal";
import { useWork } from "./work";

type Asked = Pick<MeetingAnswer, "question" | "command">;

/** Asks and keeps: the answer is in the meeting by the time it is over. A command takes the question's place; without either: what was missed. */
function useAsk(id: number, onAnswered: () => void) {
  const { doing, problem, run } = useWork(`ask-${id}`);
  const ask = (question: string, command: MeetingCommand | null = null) =>
    run(JSON.stringify({ question, command }), async () => {
      await meetingAsk(id, question, command);
      onAnswered();
    });
  return { asking: doing === null ? null : (JSON.parse(doing) as Asked), problem, ask };
}

/**
 * Questions about one meeting and their answers, also while it goes on. The field is always at the
 * bottom of the page; what was asked opens above it.
 */
export function MeetingQuestions({
  meeting,
  live,
  open,
  onOpen,
  seen,
  onPlans,
  onAnswered,
  onJump,
}: {
  meeting: Meeting;
  live: boolean;
  open: boolean;
  onOpen: (open: boolean) => void;
  seen: Seen;
  onPlans: () => void;
  onAnswered: () => void;
  onJump: (startMs: number) => void;
}) {
  const t = useT();
  const { asking, problem, ask } = useAsk(meeting.id, onAnswered);
  const [question, setQuestion] = useState("");
  const list = useRef<HTMLDivElement>(null);
  const field = useRef<HTMLInputElement>(null);
  const count = meeting.answers.length;
  // The newest is at the bottom, by the field. An answer is read from its beginning.
  useEffect(() => {
    if (!open || !list.current) return;
    if (asking !== null) list.current.scrollTop = list.current.scrollHeight;
    else list.current.querySelector("article:last-of-type")?.scrollIntoView({ block: "nearest" });
  }, [open, count, asking === null]);
  if (meeting.turns.length === 0) return null;

  const ready = asking === null;
  const send = (text: string, command: MeetingCommand | null = null) => {
    if (!ready) return;
    onOpen(true);
    void ask(text, command);
  };
  const close = () => {
    onOpen(false);
    field.current?.blur();
  };
  const key = problem === null ? null : askProblem(problem);
  const wanted = question.trim();
  return (
    <div className="ask-dock" onKeyDown={(event) => event.key === "Escape" && close()}>
      {open && (
        <div className="ask-panel">
          <div className="ask-head">
            <h2>{t("kotib.ask")}</h2>
            <button type="button" className="icon-btn" aria-label={t("kotib.askClose")} title={t("kotib.askClose")} onClick={close}>
              <X size={14} strokeWidth={1.6} />
            </button>
          </div>
          <div className="questions" ref={list}>
            {count === 0 && asking === null && <p className="muted">{t("kotib.askEmpty")}</p>}
            {meeting.answers.map((item, index) => (
              <Answer key={index} item={item} mark={answerKey(index)} seen={seen} onJump={onJump} />
            ))}
            {asking !== null && (
              <article>
                <Question {...asked(asking)} />
                <p className="answer thinking" role="status">
                  <Waves />
                  {t("kotib.asking")}
                </p>
              </article>
            )}
            {key && (
              <p className="inline-problem" role="alert">
                {t(key)}
                {(key === "kotib.askPlan" || key === "kotib.summaryQuota") && (
                  <button type="button" className="btn soft" onClick={onPlans}>
                    {t("kotib.plans")}
                  </button>
                )}
              </p>
            )}
          </div>
          {!live && (
            <div className="meeting-commands" role="group" aria-label={t("kotib.commands")}>
              {MEETING_COMMANDS.map((command) => (
                <button key={command} type="button" className="chip" disabled={!ready} onClick={() => send("", command)}>
                  {t(COMMAND_NAMES[command])}
                </button>
              ))}
            </div>
          )}
          <p className="muted question-note">{t("kotib.askNote")}</p>
        </div>
      )}
      <form
        className="question-form"
        onSubmit={(event) => {
          event.preventDefault();
          if (!ready || wanted === "") return;
          setQuestion("");
          send(wanted);
        }}
      >
        <input
          type="text"
          ref={field}
          value={question}
          maxLength={1000}
          placeholder={t("kotib.askHint")}
          aria-label={t("kotib.askHint")}
          onFocus={() => onOpen(true)}
          onChange={(event) => setQuestion(event.target.value)}
        />
        {live && wanted === "" && (
          <button type="button" className="chip" disabled={!ready} onClick={() => send("")}>
            {t("kotib.missed")}
          </button>
        )}
        <button type="submit" className="ask-send" aria-label={t("kotib.askSend")} title={t("kotib.askSend")} disabled={!ready || wanted === ""}>
          <ArrowUp size={15} strokeWidth={2} />
        </button>
      </form>
    </div>
  );
}

const asked = ({ question, command }: Asked): Asked => ({ question, command });

function Question({ question, command }: Asked) {
  const t = useT();
  return <p className="question">{command ? t(COMMAND_NAMES[command]) : question || t("kotib.missed")}</p>;
}

function Answer({ item, mark, seen, onJump }: { item: MeetingAnswer; mark: string; seen: Seen; onJump: (startMs: number) => void }) {
  const t = useT();
  const fresh = useFresh(seen, mark);
  return (
    <article>
      <Question {...asked(item)} />
      <p className="answer">
        <Reveal text={item.answer} fresh={fresh} />
      </p>
      <div className="answer-moments">
        <CopyAnswer text={item.answer} />
        {item.moments.map((startMs) => (
          <button key={startMs} type="button" className="meeting-at" title={t("kotib.showInText")} onClick={() => onJump(startMs)}>
            {clock(Math.floor(startMs / 1000))}
          </button>
        ))}
      </div>
    </article>
  );
}

/** A written message is there to be sent. */
export function CopyAnswer({ text }: { text: string }) {
  const t = useT();
  const [copied, setCopied] = useState(false);
  const copy = () =>
    void copyText(text).then(
      () => {
        setCopied(true);
        setTimeout(() => setCopied(false), 1500);
      },
      () => setCopied(false),
    );
  return (
    <button type="button" className="icon-btn" aria-label={t("files.copy")} title={t(copied ? "files.copied" : "files.copy")} onClick={copy}>
      {copied ? <Check size={13} strokeWidth={1.6} /> : <Copy size={13} strokeWidth={1.6} />}
    </button>
  );
}
