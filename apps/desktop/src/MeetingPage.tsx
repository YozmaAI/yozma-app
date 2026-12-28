import { ArrowLeft, Check, Copy, Sparkles, Square, ThumbsDown, ThumbsUp, Trash2 } from "lucide-react";
import { type CSSProperties, type FocusEvent, Fragment, type ReactElement, useCallback, useContext, useEffect, useRef, useState } from "react";
import { useAppEvent } from "./app-event";
import {
  MEETING_SAID,
  MEETINGS_CHANGED,
  MEETING_TEMPLATES,
  type Meeting,
  type MeetingSaid,
  type MeetingState,
  type MeetingSummary,
  type MeetingTemplate,
  type MeetingTurn,
  type SummaryPoint,
  copyText,
  meeting as readMeeting,
  meetingDelete,
  meetingName,
  meetingPeopleMerge,
  meetingPersonName,
  meetingSetNotes,
  meetingSetTitle,
  meetingStop,
  meetingRate,
  meetingSummarize,
  meetingTranslate,
} from "./api";
import { clock } from "./files";
import { dayKey, formatDay, formatTimeOfDay } from "./format";
import { LOCALES, LOCALE_NAMES, type Locale, LocaleContext, type Translate, translator, useT } from "./i18n";
import { CopyAnswer, MeetingQuestions } from "./MeetingQuestions";
import { TEMPLATE_NAMES, answerKey, blocksOf, freeGuests, givenName, meetingText, nameProblem, numbersOf, speakerNames, stepNote, summaryProblem, summaryText, traceOf, translateProblem, withMerged, withName, withTurn } from "./meetings";
import { Tabs } from "./PageHead";
import { Reveal, type Seen, Skeleton, Waves, pacer, useFresh } from "./Reveal";
import { Select } from "./Select";
import { useWork } from "./work";

const SAVE_AFTER_MS = 600;

export type MeetingTab = "text" | "notes" | "summary" | "ask";
/** A meeting to show, and where in it. */
export interface Opening {
  id: number;
  tab?: MeetingTab;
  startMs?: number | null;
}

/** One meeting: a page to read, with what to ask it always at the bottom. */
export function MeetingView({ id, at, state, onPlans, onBack }: { id: number; at: Opening; state: MeetingState | null; onPlans: () => void; onBack: () => void }) {
  const t = useT();
  const [meeting, setMeeting] = useState<Meeting | null>(null);
  const [tab, setTab] = useState<MeetingTab>(at.tab && at.tab !== "ask" ? at.tab : "text");
  const [jump, setJump] = useState<number | null>(at.startMs ?? null);
  const [copied, setCopied] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const [problem, setProblem] = useState(false);
  const [asking, setAsking] = useState(at.tab === "ask");
  const seen = useRef<Seen>(new Set());
  const live = state?.recording === id;
  const finishing = state?.finishing === id;
  const naming = state?.naming.includes(id) ?? false;
  const writing = state?.summarizing.includes(id) ?? false;

  const opened = useRef(false);
  const kept = useRef({ title: "", notes: "" });
  // A title or a note being typed is not read back over. One left alone since it was read is: it may have
  // been changed on another computer.
  const readAgain = useCallback(() => {
    readMeeting(id).then(
      (found) => {
        if (!found) return onBack();
        if (!opened.current) {
          opened.current = true;
          for (const key of keysOf(found)) seen.current.add(key);
          // What it came to is what a finished meeting is opened for.
          if (!at.tab && found.endedAt !== null && found.summary) setTab("summary");
        }
        const before = kept.current;
        kept.current = { title: found.title, notes: found.notes };
        setMeeting(
          (old) =>
            old && {
              ...found,
              title: old.title === before.title ? found.title : old.title || found.title,
              notes: old.notes === before.notes ? found.notes : old.notes,
            },
        );
        setMeeting((old) => old ?? found);
      },
      () => setProblem(true),
    );
    // `onBack` is new on each render of the page; the meeting is the same.
  }, [id]);
  useEffect(readAgain, [readAgain]);
  useAppEvent(MEETINGS_CHANGED, readAgain);
  useAppEvent<MeetingSaid>(MEETING_SAID, (said) => {
    if (said.id === id) setMeeting((old) => old && { ...old, turns: withTurn(old.turns, said.turn) });
  });

  // Said while another part is open: it is read there later, not watched coming.
  useEffect(() => {
    if (meeting && tab !== "text") for (const turn of meeting.turns) seen.current.add(turnKey(turn));
  }, [meeting, tab]);
  // Being written without having been asked for here, as the meeting ended.
  const none = meeting !== null && meeting.summary === null;
  useEffect(() => {
    if (writing && none) setTab((old) => (old === "text" ? "summary" : old));
  }, [writing, none]);

  const saveTitle = useSaver((title) => meetingSetTitle(id, title), setProblem);
  const saveNotes = useSaver((notes) => meetingSetNotes(id, notes), setProblem);

  if (!meeting) return problem ? <p className="inline-problem">{t("history.actionFailed")}</p> : null;

  const showInText = (startMs: number) => {
    setJump(startMs);
    setTab("text");
    setAsking(false);
  };

  // Shown at once; what is read back after it is what was kept.
  const keep = (kept: Promise<void>) =>
    void kept.then(readAgain, () => {
      setProblem(true);
      readAgain();
    });
  const rename = (person: number, name: string) => {
    setMeeting((old) => old && { ...old, people: withName(old.people, person, name) });
    keep(meetingPersonName(id, person, name));
  };
  const merge = (from: number, into: number, name: string) => {
    // A name already given is not lost by choosing the one without.
    const carried = givenName(meeting.people, into) === "" ? name : "";
    setMeeting((old) => {
      if (!old) return old;
      const merged = withMerged(old, from, into);
      return carried ? { ...merged, people: withName(merged.people, into, carried) } : merged;
    });
    keep(meetingPeopleMerge(id, from, into).then(() => (carried ? meetingPersonName(id, into, carried) : undefined)));
  };

  const copy = async () => {
    try {
      await copyText(meetingText(meeting, t));
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    } catch {
      setCopied(false);
    }
  };

  const remove = async () => {
    try {
      await meetingDelete(id);
      onBack();
    } catch {
      setProblem(true);
    }
  };

  return (
    <div className="page-inner narrow meeting-page">
      <div className="meeting-top">
        <button type="button" className="btn link meeting-back" onClick={onBack}>
          <ArrowLeft size={14} strokeWidth={1.6} />
          {t("kotib.back")}
        </button>
        <div className="row-actions">
          {live && (
            <>
              <span className="meeting-live">
                <span className="live-dot" aria-hidden="true" />
                <Elapsed since={meeting.startedAt} />
              </span>
              <button type="button" className="btn solid" onClick={() => void meetingStop()}>
                <Square size={12} strokeWidth={2} />
                {t("kotib.stop")}
              </button>
            </>
          )}
          {finishing && (
            <span className="meeting-live muted" role="status">
              <Waves />
              {t("kotib.finishing")}
            </span>
          )}
          {!live && !finishing && (
            <>
              <button type="button" className="icon-btn" aria-label={t("files.copy")} title={t(copied ? "files.copied" : "files.copy")} onClick={() => void copy()}>
                {copied ? <Check size={14} strokeWidth={1.6} /> : <Copy size={14} strokeWidth={1.6} />}
              </button>
              {confirming ? (
                <button type="button" className="btn soft" autoFocus onClick={() => void remove()} onBlur={() => setConfirming(false)}>
                  {t("history.deleteConfirm")}
                </button>
              ) : (
                <button type="button" className="icon-btn" aria-label={t("history.delete")} title={t("history.delete")} onClick={() => setConfirming(true)}>
                  <Trash2 size={14} strokeWidth={1.6} />
                </button>
              )}
            </>
          )}
        </div>
      </div>
      <MeetingTitle
        title={meeting.title}
        naming={naming}
        seen={seen.current}
        onChange={(title) => {
          setMeeting({ ...meeting, title });
          saveTitle(title);
        }}
      />
      <MeetingFacts meeting={meeting} nameable={!live && !finishing && !naming && meeting.title === "" && meeting.turns.length > 0} onNamed={readAgain} />
      {problem && (
        <p className="inline-problem" role="alert">
          {t("history.actionFailed")}
        </p>
      )}
      {live && <Consent />}
      {live && state?.micProblem && <p className="inline-problem">{t("kotib.noMic")}</p>}
      {live && state?.onlyMic && <p className="inline-problem">{t("kotib.onlyMic")}</p>}
      <Tabs
        label={t("nav.kotib")}
        current={tab}
        onChange={setTab}
        tabs={[
          { id: "text", label: t("kotib.text") },
          { id: "notes", label: t("kotib.notes") },
          { id: "summary", label: t("kotib.summary") },
        ]}
      />
      {tab === "summary" && (
        <Summary
          meeting={meeting}
          ready={!live && !finishing}
          writing={writing}
          seen={seen.current}
          onPlans={onPlans}
          onMade={readAgain}
          onJump={showInText}
        />
      )}
      {tab === "notes" && (
        <textarea
          className="note-field meeting-notes"
          value={meeting.notes}
          placeholder={t("kotib.notesHint")}
          aria-label={t("kotib.notes")}
          onChange={(event) => {
            setMeeting({ ...meeting, notes: event.target.value });
            saveNotes(event.target.value);
          }}
        />
      )}
      {tab === "text" && !live && !finishing && !writing && none && meeting.turns.length > 0 && (
        <div className="meeting-next">
          <span>{t("kotibIntro.next")}</span>
          <button type="button" className="btn solid" onClick={() => setTab("summary")}>
            {t("kotib.summary")}
          </button>
        </div>
      )}
      {tab === "text" && <Transcript meeting={meeting} live={live} seen={seen.current} jump={jump} onJumped={() => setJump(null)} onRename={rename} onMerge={merge} />}
      <MeetingQuestions meeting={meeting} live={live} open={asking} onOpen={setAsking} seen={seen.current} onPlans={onPlans} onAnswered={readAgain} onJump={showInText} />
    </div>
  );
}

const turnKey = (turn: Pick<MeetingTurn, "side" | "startMs">) => `${turn.side}-${turn.startMs}`;
/** The same one, whatever it has been translated into since. */
const summaryKey = ({ translations: _, ...summary }: MeetingSummary) => `summary-${JSON.stringify(summary)}`;

/** All there is in a meeting as it is opened. */
function keysOf(meeting: Meeting): string[] {
  return [
    ...meeting.turns.map(turnKey),
    ...meeting.answers.map((_, index) => answerKey(index)),
    ...(meeting.summary ? [summaryKey(meeting.summary)] : []),
    ...(meeting.title ? ["title"] : []),
  ];
}

/** Its name, typed by the person or, once the meeting is over, thought of by a model. */
function MeetingTitle({ title, naming, seen, onChange }: { title: string; naming: boolean; seen: Seen; onChange: (title: string) => void }) {
  const t = useT();
  const [typed, setTyped] = useState(false);
  // A name that came by itself clears up as words do.
  const came = title !== "" && !typed && !seen.has("title");
  return (
    <input
      type="text"
      className={`meeting-title${naming && title === "" ? " naming" : ""}${came ? " came" : ""}`}
      value={title}
      maxLength={200}
      placeholder={t(naming ? "kotib.naming" : "kotib.untitled")}
      aria-label={t("kotib.titleLabel")}
      onAnimationEnd={() => came && seen.add("title")}
      onChange={(event) => {
        setTyped(true);
        seen.add("title");
        onChange(event.target.value);
      }}
    />
  );
}

/** When it was, how long, and who spoke. */
function MeetingFacts({ meeting, nameable, onNamed }: { meeting: Meeting; nameable: boolean; onNamed: () => void }) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const work = useWork(`name-${meeting.id}`);
  const nameOf = speakerNames(meeting, t);
  const people = numbersOf(meeting.turns);
  const name = () =>
    work.run("name", async () => {
      await meetingName(meeting.id);
      onNamed();
    });
  return (
    <>
      <div className="meeting-facts">
        <span>
          {formatDay(dayKey(meeting.startedAt, new Date()), locale, t)}, {formatTimeOfDay(meeting.startedAt)}
        </span>
        {meeting.endedAt !== null && <span>{clock(Math.round((meeting.endedAt - meeting.startedAt) / 1000))}</span>}
        {people.length > 1 && (
          <span className="faces">
            {people.slice(0, FACES).map((person) => {
              const name = nameOf({ side: "them", person });
              return (
                <i key={person} className={`face who-${colourOf(person)}`} title={name}>
                  {givenName(meeting.people, person) === "" ? person : [...name][0]?.toUpperCase()}
                </i>
              );
            })}
            {people.length > FACES && <span>+{people.length - FACES}</span>}
          </span>
        )}
        {nameable && (
          <button type="button" className="btn link meeting-name" disabled={work.doing !== null} onClick={() => void name()}>
            <Sparkles size={13} strokeWidth={1.6} />
            {t("kotib.name")}
          </button>
        )}
      </div>
      {work.problem !== null && nameable && (
        <p className="inline-problem" role="alert">
          {t(nameProblem(work.problem))}
        </p>
      )}
    </>
  );
}

/** Saves a moment after typing stops, and at once when the page closes. */
function useSaver(save: (text: string) => Promise<void>, failed: (problem: boolean) => void) {
  const waiting = useRef<{ text: string; timer: ReturnType<typeof setTimeout> } | null>(null);
  const latest = useRef(save);
  latest.current = save;
  const flush = useCallback(() => {
    const due = waiting.current;
    if (!due) return;
    clearTimeout(due.timer);
    waiting.current = null;
    latest.current(due.text).catch(() => failed(true));
  }, [failed]);
  useEffect(() => flush, [flush]);
  return useCallback(
    (text: string) => {
      if (waiting.current) clearTimeout(waiting.current.timer);
      waiting.current = { text, timer: setTimeout(flush, SAVE_AFTER_MS) };
    },
    [flush],
  );
}

function Elapsed({ since }: { since: number }) {
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, []);
  return <span>{clock(Math.max(0, Math.floor((now - since) / 1000)))}</span>;
}

/** Nobody else sees that a meeting is being written down, so the person is asked to say so. */
function Consent() {
  const t = useT();
  const [copied, setCopied] = useState(false);
  const [hidden, setHidden] = useState(false);
  if (hidden) return null;
  const copy = () =>
    void copyText(t("kotib.consentMessage")).then(
      () => setCopied(true),
      () => setCopied(false),
    );
  return (
    <div className="meeting-consent">
      <p>{t("kotib.consent")}</p>
      <div className="row-actions">
        <button type="button" className="btn soft" onClick={copy}>
          {t(copied ? "files.copied" : "kotib.consentCopy")}
        </button>
        <button type="button" className="btn" onClick={() => setHidden(true)}>
          {t("kotib.consentDone")}
        </button>
      </div>
    </div>
  );
}

/** What a model made of the meeting. Only the text goes to it, and only when the person asks. */
function Summary({ meeting, ready, writing, seen, onPlans, onMade, onJump }: { meeting: Meeting; ready: boolean; writing: boolean; seen: Seen; onPlans: () => void; onMade: () => void; onJump: (startMs: number) => void }) {
  const t = useT();
  const work = useWork(`summary-${meeting.id}`);
  // It may also have been begun without this page, as the meeting ended.
  const busy = work.doing !== null || writing;
  const [template, setTemplate] = useState<MeetingTemplate | null>(null);
  const chosen = template ?? meeting.summary?.template ?? "general";
  const problem = work.problem === null ? null : summaryProblem(work.problem);
  const make = () =>
    work.run("summary", async () => {
      await meetingSummarize(meeting.id, chosen);
      onMade();
    });

  const { summary } = meeting;
  const locked = problem === "kotib.summaryPlan" || problem === "kotib.summaryQuota";
  const [language, setLanguage] = useState<Locale | null>(null);
  const translation = useWork(`translate-${meeting.id}`);
  const translating = translation.doing as Locale | null;
  const other = language && summary?.translations?.[language];
  const shown = other || summary;
  // The headings are in the language of the text under them: it may be sent on.
  const inWords = other ? translator(language) : t;
  const read = (to: Locale | null) => {
    setLanguage(to);
    if (to === null || summary?.translations?.[to]) return;
    void translation.run(to, async () => {
      await meetingTranslate(meeting.id, to);
      onMade();
    });
  };
  const untold = translation.problem === null || translating ? null : translateProblem(translation.problem);
  return (
    <div className="meeting-summary">
      {summary && shown && !summary.draft && !busy && (
        <div className="summary-tools">
          <SummaryLanguage summary={summary} current={translating ?? (other ? language : null)} disabled={translating !== null} onChoose={read} />
          <CopyAnswer text={summaryText(shown, inWords)} />
          {translating && (
            <span className="summary-telling" role="status">
              <Waves />
              {t("kotib.translating")}
            </span>
          )}
        </div>
      )}
      {untold && !busy && (
        <p className="inline-problem summary-untold" role="alert">
          {t(untold)}
          {untold === "kotib.translatePlan" && (
            <button type="button" className="btn soft" onClick={onPlans}>
              {t("kotib.plans")}
            </button>
          )}
        </p>
      )}
      {busy && <Progress step={summary?.draft ? 2 : 1} again={summary !== null && !summary.draft} />}
      {summary?.draft && !busy && <p className="muted meeting-draft">{t("kotib.draftOnly")}</p>}
      {shown ? <SummaryBody key={summaryKey(shown)} summary={shown} t={inWords} fading={busy || translating !== null} seen={seen} onJump={onJump} /> : busy && <Skeleton lines={[94, 78, 0, 36, 88, 82, 60]} />}
      {problem && (
        <p className="inline-problem" role="alert">
          {t(problem)}
        </p>
      )}
      {summary && !summary.draft && !busy && <Rating key={`rating-${summaryKey(summary)}`} id={meeting.id} trace={traceOf(summaryKey(summary))} />}
      <div className="meeting-make" hidden={busy}>
        <Select aria-label={t("kotib.kind")} title={t("kotib.kind")} value={chosen} disabled={busy} onChange={(event) => setTemplate(event.target.value as MeetingTemplate)}>
          {MEETING_TEMPLATES.map((kind) => (
            <option key={kind} value={kind}>
              {t(TEMPLATE_NAMES[kind])}
            </option>
          ))}
        </Select>
        <button type="button" className={summary && !summary.draft ? "btn" : "btn solid"} disabled={busy || !ready || meeting.turns.length === 0} onClick={() => void make()}>
          {!summary && <Sparkles size={13} strokeWidth={1.6} />}
          {t(summary ? "kotib.summaryAgain" : "kotib.summaryMake")}
        </button>
        {locked && (
          <button type="button" className="btn soft" onClick={onPlans}>
            {t("kotib.plans")}
          </button>
        )}
        {!summary && !busy && <span className="muted">{t(ready ? "kotib.summaryNote" : "kotib.summaryNotReady")}</span>}
      </div>
    </div>
  );
}

/** As it was written, or in one of the app's languages. */
function SummaryLanguage({ summary, current, disabled, onChoose }: { summary: MeetingSummary; current: Locale | null; disabled: boolean; onChoose: (to: Locale | null) => void }) {
  const t = useT();
  return (
    <Select
      aria-label={t("kotib.summaryLanguage")}
      title={t("kotib.summaryLanguage")}
      value={current ?? summary.language ?? ""}
      disabled={disabled}
      onChange={(event) => {
        const to = event.target.value as Locale | "";
        onChoose(to === "" || to === summary.language ? null : to);
      }}
    >
      {!summary.language && <option value="">{t("kotib.asWritten")}</option>}
      {LOCALES.map((locale) => (
        <option key={locale} value={locale}>
          {LOCALE_NAMES[locale]}
        </option>
      ))}
    </Select>
  );
}

const RATED_KEY = "yozma.kotib-rated";
const RATED_KEPT = 50;

/** What was said of each summary, so that nobody is asked twice. By a trace: this is kept in the open. */
function ratings(): Record<string, boolean> {
  try {
    return JSON.parse(localStorage.getItem(RATED_KEY) ?? "{}") as Record<string, boolean>;
  } catch {
    return {};
  }
}

/** One press, and it can be changed. Only yes or no goes out, never the meeting. */
function Rating({ id, trace }: { id: number; trace: number }) {
  const t = useT();
  const key = `${id}:${trace}`;
  const [said, setSaid] = useState<boolean | null>(() => ratings()[key] ?? null);
  const [failed, setFailed] = useState(false);
  const say = (useful: boolean) => {
    const before = said;
    setSaid(useful);
    setFailed(false);
    meetingRate(id, useful).then(
      () => localStorage.setItem(RATED_KEY, JSON.stringify(Object.fromEntries([...Object.entries(ratings()).filter(([one]) => one !== key), [key, useful]].slice(-RATED_KEPT)))),
      () => {
        setSaid(before);
        setFailed(true);
      },
    );
  };
  return (
    <div className="meeting-rating" role="group" aria-label={t("kotib.rate")}>
      <span role="status">{t(failed ? "kotib.rateFailed" : said === null ? "kotib.rate" : "kotib.rateThanks")}</span>
      <button type="button" className="icon-btn" aria-label={t("kotib.rateYes")} title={t("kotib.rateYes")} aria-pressed={said === true} onClick={() => say(true)}>
        <ThumbsUp size={14} strokeWidth={1.6} />
      </button>
      <button type="button" className="icon-btn" aria-label={t("kotib.rateNo")} title={t("kotib.rateNo")} aria-pressed={said === false} onClick={() => say(false)}>
        <ThumbsDown size={14} strokeWidth={1.6} />
      </button>
    </div>
  );
}

/** How far the summary is: first how the meeting ended, then all of it. */
function Progress({ step, again }: { step: 1 | 2; again: boolean }) {
  const t = useT();
  return (
    <div className="writing-card" role="status">
      <Waves />
      <div>
        <strong key={step}>{t(step === 1 ? "kotib.summaryMaking" : "kotib.summaryWhole")}</strong>
        {/* One that is there already is written again in one go. */}
        {!again && <small>{t("kotib.step", { n: step, of: 2 })}</small>}
      </div>
    </div>
  );
}

function SummaryBody({ summary, t, fading, seen, onJump }: { summary: MeetingSummary; t: Translate; fading: boolean; seen: Seen; onJump: (startMs: number) => void }) {
  const fresh = useFresh(seen, summaryKey(summary));
  // In the order it is read, so that each part begins where the one above it ended.
  const { tldr, decisions, nextSteps, topics, openQuestions } = summary;
  const pace = pacer([tldr, ...decisions.map(({ text }) => text), ...nextSteps.map(({ action }) => action), ...topics.flatMap(({ points }) => points.map(({ text }) => text)), ...openQuestions.map(({ text }) => text)]);
  const line = (key: number, text: string, startMs: number, note = "") => {
    const paced = pace(text);
    return (
      <li key={key} className={fresh ? "comes" : undefined} style={{ "--at": `${Math.round(paced.from)}ms` } as CSSProperties}>
        <span>
          <Reveal text={text} fresh={fresh} pace={paced} />
          {note && <small>{note}</small>}
        </span>
        <button type="button" className="meeting-at" title={t("kotib.showInText")} onClick={() => onJump(startMs)}>
          {clock(Math.floor(startMs / 1000))}
        </button>
      </li>
    );
  };
  const section = (title: string, kind: string, lines: ReactElement<{ style: CSSProperties }>[], key: string = title) =>
    lines.length > 0 && (
      <section key={key} className={kind}>
        {/* With the first line under it. */}
        <h2 className={fresh ? "comes" : undefined} style={lines[0]?.props.style}>
          {title}
        </h2>
        <ul>{lines}</ul>
      </section>
    );
  const points = (items: SummaryPoint[]) => items.map((item, index) => line(index, item.text, item.startMs));
  return (
    <div className={`summary-body${fading ? " fading" : ""}`}>
      <p className="meeting-tldr">
        <Reveal text={tldr} fresh={fresh} pace={pace(tldr)} />
      </p>
      {section(t("kotib.decisions"), "decided", points(decisions))}
      {section(
        t("kotib.nextSteps"),
        "steps",
        nextSteps.map((step, index) => line(index, step.action, step.startMs, stepNote(step))),
      )}
      {topics.map((topic, index) => section(topic.title, "topic", points(topic.points), `topic-${index}`))}
      {section(t("kotib.openQuestions"), "open", points(openQuestions))}
    </div>
  );
}

/** How many colours there are for the others' names; after that they repeat. */
const WHO_COLOURS = 6;
const colourOf = (person: number) => ((person - 1) % WHO_COLOURS) + 1;
/** So many of those who spoke are shown by the title. */
const FACES = 5;

function Transcript({
  meeting,
  live,
  seen,
  jump,
  onJumped,
  onRename,
  onMerge,
}: {
  meeting: Meeting;
  live: boolean;
  seen: Seen;
  jump: number | null;
  onJumped: () => void;
  onRename: (person: number, name: string) => void;
  onMerge: (from: number, into: number, name: string) => void;
}) {
  const t = useT();
  const end = useRef<HTMLDivElement>(null);
  const blocks = blocksOf(meeting.turns);
  const nameOf = speakerNames(meeting, t);
  const numbers = numbersOf(meeting.turns);
  // The place whose name is being edited, by when it was said.
  const [editing, setEditing] = useState<number | null>(null);
  // Closed with the keyboard or a chip: back to the name, which a merge may have moved up a block.
  const text = useRef<HTMLDivElement>(null);
  const backTo = useRef<number | null>(null);
  useEffect(() => {
    if (editing !== null || backTo.current === null) return;
    const at = blocks.filter((block) => block.startMs <= (backTo.current ?? 0)).length - 1;
    backTo.current = null;
    text.current?.children[at]?.querySelector<HTMLElement>("button.meeting-who")?.focus();
  }, [editing]);
  const close = (startMs: number, refocus: boolean) => {
    if (refocus) backTo.current = startMs;
    setEditing(null);
  };
  // New words come at the bottom; whoever scrolled up to read is left there.
  useEffect(() => {
    const mark = end.current;
    if (!live || !mark) return;
    if (mark.getBoundingClientRect().top < window.innerHeight + 240) mark.scrollIntoView({ block: "end" });
  }, [live, meeting.turns]);
  // From the summary: the words it rests on, shown for a moment.
  const target = jump === null ? -1 : blocks.filter((block) => block.startMs <= jump).length - 1;
  const found = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (jump === null) return;
    found.current?.scrollIntoView({ block: "center" });
    const timer = setTimeout(onJumped, 2500);
    return () => clearTimeout(timer);
    // `onJumped` is new on each render; the place to go is the same.
  }, [jump]);
  if (blocks.length === 0)
    return (
      <div className="empty meeting-empty">
        {live && <Waves />}
        <p>{t(live ? "kotib.listening" : "kotib.noText")}</p>
      </div>
    );
  return (
    <div className="meeting-text" ref={text}>
      {blocks.map((block, index) => (
        <div
          key={`${block.side}-${block.startMs}`}
          ref={index === target ? found : undefined}
          className={`meeting-turn ${block.side}${block.person === null ? "" : ` who-${colourOf(block.person)}`}${index === target ? " found" : ""}`}
        >
          <div className="meeting-by">
            {block.person === null ? (
              <span className="meeting-who">{nameOf(block)}</span>
            ) : editing === block.startMs ? (
              <PersonEditor
                key={block.person}
                person={block.person}
                name={givenName(meeting.people, block.person)}
                placeholder={speakerNames({ turns: meeting.turns, people: [] }, t)(block)}
                others={numbers.filter((other) => other !== block.person).map((person) => ({ person, name: nameOf({ side: "them", person }) }))}
                guests={freeGuests(meeting)}
                onRename={onRename}
                onMerge={onMerge}
                onClose={(refocus) => close(block.startMs, refocus)}
              />
            ) : (
              <button
                type="button"
                className="meeting-who"
                title={t("kotib.personRename")}
                onClick={() => setEditing(block.startMs)}
              >
                {nameOf(block)}
              </button>
            )}
            <time>{clock(Math.floor(block.startMs / 1000))}</time>
          </div>
          <p>
            {block.said.map((turn, index) => (
              <Fragment key={turnKey(turn)}>
                {index > 0 && " "}
                <Said text={turn.text} mark={turnKey(turn)} seen={seen} />
              </Fragment>
            ))}
          </p>
        </div>
      ))}
      <div ref={end} className="meeting-hearing">
        {live && (
          <>
            <Waves />
            {t("kotib.hearing")}
          </>
        )}
      </div>
    </div>
  );
}

/** A sentence: one that has only just been said comes word by word. */
function Said({ text, mark, seen }: { text: string; mark: string; seen: Seen }) {
  return <Reveal text={text} fresh={useFresh(seen, mark)} />;
}

/** Who one of the others is: a name for all they said, or another number that was them too. */
function PersonEditor({
  person,
  name,
  placeholder,
  others,
  guests,
  onRename,
  onMerge,
  onClose,
}: {
  person: number;
  name: string;
  placeholder: string;
  others: { person: number; name: string }[];
  /** Those invited whose name nobody has yet. */
  guests: string[];
  onRename: (person: number, name: string) => void;
  onMerge: (from: number, into: number, name: string) => void;
  onClose: (refocus: boolean) => void;
}) {
  const t = useT();
  const [typed, setTyped] = useState(name);
  const wanted = typed.trim().replace(/\s+/g, " ");
  const save = (refocus: boolean) => {
    if (wanted !== name) onRename(person, wanted);
    onClose(refocus);
  };
  const left = (event: FocusEvent<HTMLFormElement>) => {
    if (!event.currentTarget.contains(event.relatedTarget)) save(false);
  };
  return (
    <form
      className="person-editor"
      onSubmit={(event) => {
        event.preventDefault();
        save(true);
      }}
      onBlur={left}
      onKeyDown={(event) => event.key === "Escape" && onClose(true)}
    >
      <input
        type="text"
        value={typed}
        maxLength={60}
        placeholder={placeholder}
        aria-label={t("kotib.personName")}
        autoFocus
        onFocus={(event) => event.target.select()}
        onChange={(event) => setTyped(event.target.value)}
      />
      {guests.length > 0 && (
        <div className="person-same" role="group" aria-label={t("kotib.guests")}>
          <span className="muted">{t("kotib.guests")}</span>
          {guests.map((guest) => (
            <button
              key={guest}
              type="button"
              className="chip"
              // As with the chips below, the field keeps the focus.
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => {
                onRename(person, guest.trim().replace(/\s+/g, " "));
                onClose(true);
              }}
            >
              {guest}
            </button>
          ))}
        </div>
      )}
      {others.length > 0 && (
        <div className="person-same" role="group" aria-label={t("kotib.samePerson")}>
          <span className="muted">{t("kotib.samePerson")}</span>
          {others.map((other) => (
            <button
              key={other.person}
              type="button"
              className="chip"
              // Not every system gives a pressed button the focus: the field keeps it, so it does not save and close first.
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => {
                onMerge(person, other.person, wanted);
                onClose(true);
              }}
            >
              {other.name}
            </button>
          ))}
        </div>
      )}
    </form>
  );
}
