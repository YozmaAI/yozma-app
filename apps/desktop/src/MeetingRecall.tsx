import { ArrowUp, Trash2, X } from "lucide-react";
import { useCallback, useContext, useEffect, useRef, useState } from "react";
import { type Recall, type RecallSource, recallAsk, recalls, recallsClear } from "./api";
import { clock } from "./files";
import { dayKey, formatDay } from "./format";
import { LocaleContext, useT } from "./i18n";
import type { Opening } from "./MeetingPage";
import { CopyAnswer } from "./MeetingQuestions";
import { recallProblem } from "./meetings";
import { Reveal, type Seen, Waves, useFresh } from "./Reveal";
import { useWork } from "./work";

/**
 * Questions about all the meetings, at the bottom of their list. An answer names the places it rests on, and
 * each opens its meeting there.
 */
export function MeetingRecall({
  open,
  onOpen,
  seen,
  meetings,
  onPlans,
  onMeeting,
}: {
  open: boolean;
  onOpen: (open: boolean) => void;
  seen: Seen;
  /** How many there are: an answer goes with a meeting it rests on. */
  meetings: number;
  onPlans: () => void;
  onMeeting: (opening: Opening) => void;
}) {
  const t = useT();
  const { doing, problem, run } = useWork("recall");
  const [asked, setAsked] = useState<Recall[] | null>(null);
  const [question, setQuestion] = useState("");
  const [clearing, setClearing] = useState(false);
  const list = useRef<HTMLDivElement>(null);
  const field = useRef<HTMLInputElement>(null);
  const read = useCallback(() => recalls().then(setAsked, () => setAsked([])), []);
  // Also when an answer came while another page was open.
  useEffect(() => void read(), [read, doing === null, meetings]);
  const count = asked?.length ?? 0;
  useEffect(() => {
    if (!open || !list.current) return;
    if (doing !== null) list.current.scrollTop = list.current.scrollHeight;
    else list.current.querySelector("article:last-of-type")?.scrollIntoView({ block: "nearest" });
  }, [open, count, doing]);

  const ready = doing === null;
  const wanted = question.trim();
  const close = () => {
    onOpen(false);
    setClearing(false);
    field.current?.blur();
  };
  const clear = () => {
    setClearing(false);
    void recallsClear().then(read, read);
  };
  const key = problem === null ? null : recallProblem(problem);
  return (
    <div className="ask-dock" onKeyDown={(event) => event.key === "Escape" && close()}>
      {open && (
        <div className="ask-panel">
          <div className="ask-head">
            <h2>{t("kotib.all")}</h2>
            <span className="ask-tools">
              {count > 0 &&
                ready &&
                (clearing ? (
                  <button type="button" className="btn soft" autoFocus onBlur={() => setClearing(false)} onClick={clear}>
                    {t("kotib.allClearSure")}
                  </button>
                ) : (
                  <button type="button" className="icon-btn" aria-label={t("kotib.allClear")} title={t("kotib.allClear")} onClick={() => setClearing(true)}>
                    <Trash2 size={14} strokeWidth={1.6} />
                  </button>
                ))}
              <button type="button" className="icon-btn" aria-label={t("kotib.askClose")} title={t("kotib.askClose")} onClick={close}>
                <X size={14} strokeWidth={1.6} />
              </button>
            </span>
          </div>
          <div className="questions" ref={list}>
            {asked !== null && count === 0 && ready && <p className="muted">{t("kotib.allEmpty")}</p>}
            {asked?.map((item) => <Answer key={item.id} item={item} seen={seen} onMeeting={onMeeting} />)}
            {doing !== null && (
              <article>
                <p className="question">{doing}</p>
                <p className="answer thinking" role="status">
                  <Waves />
                  {t("kotib.allAsking")}
                </p>
              </article>
            )}
            {key && (
              <p className="inline-problem" role="alert">
                {t(key)}
                {(key === "kotib.allPlan" || key === "kotib.allQuota") && (
                  <button type="button" className="btn soft" onClick={onPlans}>
                    {t("kotib.plans")}
                  </button>
                )}
              </p>
            )}
          </div>
          <p className="muted question-note">{t("kotib.allNote")}</p>
        </div>
      )}
      <form
        className="question-form"
        onSubmit={(event) => {
          event.preventDefault();
          if (!ready || wanted === "") return;
          setQuestion("");
          onOpen(true);
          void run(wanted, () => recallAsk(wanted));
        }}
      >
        <input
          type="text"
          ref={field}
          value={question}
          maxLength={1000}
          placeholder={t("kotib.allHint")}
          aria-label={t("kotib.allHint")}
          onFocus={() => onOpen(true)}
          onChange={(event) => setQuestion(event.target.value)}
        />
        <button type="submit" className="ask-send" aria-label={t("kotib.askSend")} title={t("kotib.askSend")} disabled={!ready || wanted === ""}>
          <ArrowUp size={15} strokeWidth={2} />
        </button>
      </form>
    </div>
  );
}

function Answer({ item, seen, onMeeting }: { item: Recall; seen: Seen; onMeeting: (opening: Opening) => void }) {
  const fresh = useFresh(seen, `recall-${item.id}`);
  return (
    <article>
      <p className="question">{item.question}</p>
      <p className="answer">
        <Reveal text={item.answer} fresh={fresh} />
      </p>
      <div className="answer-moments answer-sources">
        <CopyAnswer text={item.answer} />
        {item.sources.map((source, index) => (
          <Source key={index} source={source} onMeeting={onMeeting} />
        ))}
      </div>
    </article>
  );
}

function Source({ source, onMeeting }: { source: RecallSource; onMeeting: (opening: Opening) => void }) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const { meeting, title, startedAt, startMs } = source;
  const place = [formatDay(dayKey(startedAt, new Date()), locale, t), startMs === null ? null : clock(Math.floor(startMs / 1000))];
  return (
    <button type="button" className="chip answer-source" onClick={() => onMeeting({ id: meeting, tab: startMs === null ? undefined : "text", startMs })}>
      <span>{title || t("kotib.untitled")}</span>
      <small>{place.filter(Boolean).join(", ")}</small>
    </button>
  );
}
