import { useEffect, useRef, useState } from "react";
import { type Meeting, meetingAsk } from "./api";
import { clock } from "./files";
import { useT } from "./i18n";
import { askProblem } from "./meetings";
import { useWork } from "./work";

/** Asks and keeps: the answer is in the meeting by the time it is over. Without a question: what was missed. */
export function useAsk(id: number, onAnswered: () => void) {
  const { doing, problem, run } = useWork(`ask-${id}`);
  const ask = (question: string) =>
    run(question, async () => {
      await meetingAsk(id, question);
      onAnswered();
    });
  return { asking: doing, problem, ask };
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
  }, [count, asking]);

  const ready = meeting.turns.length > 0 && asking === null;
  const send = () => {
    const text = question.trim();
    if (!ready || text === "") return;
    setQuestion("");
    void ask(text);
  };
  const said = (text: string) => <p className="question">{text || t("kotib.missed")}</p>;
  const key = problem === null ? null : askProblem(problem);
  return (
    <div className="questions">
      {count === 0 && asking === null && <p className="empty">{t(meeting.turns.length === 0 ? "kotib.askNoText" : "kotib.askEmpty")}</p>}
      {meeting.answers.map((item, index) => (
        <article key={index}>
          {said(item.question)}
          <p className="answer">{item.answer}</p>
          {item.moments.length > 0 && (
            <div className="answer-moments">
              {item.moments.map((startMs) => (
                <button key={startMs} type="button" className="meeting-at" title={t("kotib.showInText")} onClick={() => onJump(startMs)}>
                  {clock(Math.floor(startMs / 1000))}
                </button>
              ))}
            </div>
          )}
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
