import { Check, Copy } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { MEETING_COMMANDS, type Meeting, type MeetingAnswer, type MeetingCommand, copyText, meetingAsk } from "./api";
import { clock } from "./files";
import { useT } from "./i18n";
import { COMMAND_NAMES, askProblem } from "./meetings";
import { useWork } from "./work";

type Asked = Pick<MeetingAnswer, "question" | "command">;

/** Asks and keeps: the answer is in the meeting by the time it is over. A command takes the question's place; without either: what was missed. */
export function useAsk(id: number, onAnswered: () => void) {
  const { doing, problem, run } = useWork(`ask-${id}`);
  const ask = (question: string, command: MeetingCommand | null = null) =>
    run(JSON.stringify({ question, command }), async () => {
      await meetingAsk(id, question, command);
      onAnswered();
    });
  return { asking: doing === null ? null : (JSON.parse(doing) as Asked), problem, ask };
}

/** Questions about one meeting and their answers, also while it goes on. */
export function MeetingQuestions({ meeting, live, onPlans, onAnswered, onJump }: { meeting: Meeting; live: boolean; onPlans: () => void; onAnswered: () => void; onJump: (startMs: number) => void }) {
  const t = useT();
  const { asking, problem, ask } = useAsk(meeting.id, onAnswered);
  const [question, setQuestion] = useState("");
  const end = useRef<HTMLFormElement>(null);
  const count = meeting.answers.length;
  // The newest is at the bottom, by the field.
  useEffect(() => {
    // Newer browsers answer with a promise, which an effect must not return.
    void end.current?.scrollIntoView({ block: "nearest" });
  }, [count, asking === null]);

  const ready = meeting.turns.length > 0 && asking === null;
  const send = () => {
    const text = question.trim();
    if (!ready || text === "") return;
    setQuestion("");
    void ask(text);
  };
  const said = ({ question, command }: Asked) => <p className="question">{command ? t(COMMAND_NAMES[command]) : question || t("kotib.missed")}</p>;
  const key = problem === null ? null : askProblem(problem);
  return (
    <div className="questions">
      {count === 0 && asking === null && <p className="empty">{t(meeting.turns.length === 0 ? "kotib.askNoText" : "kotib.askEmpty")}</p>}
      {meeting.answers.map((item, index) => (
        <article key={index}>
          {said(item)}
          <p className="answer">{item.answer}</p>
          <div className="answer-moments">
              <CopyAnswer text={item.answer} />
              {item.moments.map((startMs) => (
                <button key={startMs} type="button" className="meeting-at" title={t("kotib.showInText")} onClick={() => onJump(startMs)}>
                  {clock(Math.floor(startMs / 1000))}
                </button>
              ))}
          </div>
        </article>
      ))}
      {asking !== null && (
        <article>
          {said(asking)}
          <p className="answer muted" role="status">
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
      {!live && (
        <div className="meeting-commands" role="group" aria-label={t("kotib.commands")}>
          {MEETING_COMMANDS.map((command) => (
            <button key={command} type="button" className="chip" disabled={!ready} onClick={() => void ask("", command)}>
              {t(COMMAND_NAMES[command])}
            </button>
          ))}
        </div>
      )}
      <form
        className="question-form"
        ref={end}
        onSubmit={(event) => {
          event.preventDefault();
          send();
        }}
      >
        <input
          type="text"
          value={question}
          maxLength={1000}
          placeholder={t("kotib.askHint")}
          aria-label={t("kotib.askHint")}
          onChange={(event) => setQuestion(event.target.value)}
        />
        {live && (
          <button type="button" className="btn" disabled={!ready} onClick={() => void ask("")}>
            {t("kotib.missed")}
          </button>
        )}
        <button type="submit" className="btn solid" disabled={!ready || question.trim() === ""}>
          {t("kotib.askSend")}
        </button>
      </form>
      <p className="muted question-note">{t("kotib.askNote")}</p>
    </div>
  );
}

/** A written message is there to be sent. */
function CopyAnswer({ text }: { text: string }) {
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
