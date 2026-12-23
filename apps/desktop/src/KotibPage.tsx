import { ArrowLeft, Check, Copy, Search, Square, Trash2 } from "lucide-react";
import { type FocusEvent, useCallback, useContext, useEffect, useRef, useState } from "react";
import { useAppEvent } from "./app-event";
import { CalendarRows, UpcomingMeetings, useCalendar } from "./CalendarPanel";
import { MeetingQuestions, useAsk } from "./MeetingQuestions";
import { PageHead, Tabs } from "./PageHead";
import {
  MEETING_SAID,
  MEETINGS_CHANGED,
  MEETING_TEMPLATES,
  type ExcerptPart,
  type Meeting,
  type MeetingFound,
  type MeetingRow,
  type MeetingSaid,
  type MeetingState,
  type MeetingSummary,
  type MeetingTemplate,
  type SummaryPoint,
  copyText,
  meeting as readMeeting,
  meetingDelete,
  meetingPeopleMerge,
  meetingPersonName,
  meetingSetNotes,
  meetingSetTitle,
  meetingStart,
  meetingState,
  meetingStop,
  meetingSummarize,
  meetings as readMeetings,
  meetingsFind,
} from "./api";
import { Select } from "./Select";
import { ToggleRow } from "./SettingsPage";
import { clock } from "./files";
import { dayKey, formatDay, formatTimeOfDay } from "./format";
import { LocaleContext, type MessageKey, useT } from "./i18n";
import { TEMPLATE_NAMES, blocksOf, freeGuests, givenName, meetingText, numbersOf, speakerNames, startProblem, stepNote, summaryProblem, withMerged, withName, withTurn } from "./meetings";
import { useWork } from "./work";

const SAVE_AFTER_MS = 600;
const FIND_AFTER_MS = 150;

type MeetingTab = "text" | "notes" | "summary" | "ask";
/** A meeting to show, and where in it. */
interface Opening {
  id: number;
  tab?: MeetingTab;
  startMs?: number | null;
}

/** Kotib: meetings written down on this computer, one side at a time. */
export function KotibPage({
  detect,
  onDetect,
  auto,
  onAuto,
  remind,
  onRemind,
  opened,
  onOpened,
  onPlans,
}: {
  detect: boolean;
  onDetect: (on: boolean) => void;
  /** Whether every meeting is summed up as it ends. */
  auto: boolean;
  onAuto: (on: boolean) => void;
  /** Whether a card comes up a minute before a meeting in the calendar. */
  remind: boolean;
  onRemind: (on: boolean) => void;
  /** A meeting to open right away, asked for outside this page. */
  opened: number | null;
  onOpened: () => void;
  onPlans: () => void;
}) {
  const t = useT();
  const [state, setState] = useState<MeetingState | null>(null);
  const [rows, setRows] = useState<MeetingRow[] | null>(null);
  const [open, setOpen] = useState<Opening | null>(null);
  const [searching, setSearching] = useState(false);
  const [query, setQuery] = useState("");
  const [found, setFound] = useState<MeetingFound[] | null>(null);
  const [starting, setStarting] = useState(false);
  const [problem, setProblem] = useState<MessageKey | null>(null);
  const { calendar, read: readCalendar } = useCalendar();

  const read = useCallback(() => {
    void meetingState().then(setState, () => undefined);
    void readMeetings().then(setRows, () => setProblem("history.actionFailed"));
  }, []);
  useEffect(read, [read]);
  useAppEvent(MEETINGS_CHANGED, read);
  useEffect(() => {
    if (opened === null) return;
    setOpen({ id: opened });
    onOpened();
  }, [opened, onOpened]);
  // Again when the meetings change, and what was found stays on the screen until then.
  const wanted = query.trim();
  useEffect(() => {
    if (wanted === "") return setFound(null);
    let current = true;
    const timer = setTimeout(() => {
      meetingsFind(wanted).then(
        (meetings) => current && setFound(meetings),
        () => current && setProblem("history.actionFailed"),
      );
    }, FIND_AFTER_MS);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [wanted, rows]);

  const start = async () => {
    setStarting(true);
    setProblem(null);
    try {
      setOpen({ id: await meetingStart() });
    } catch (error) {
      setProblem(startProblem(error));
    }
    setStarting(false);
    read();
  };

  if (open !== null) {
    return (
      <MeetingView
        key={open.id}
        id={open.id}
        at={open}
        state={state}
        onPlans={onPlans}
        onBack={() => {
          setOpen(null);
          read();
        }}
      />
    );
  }

  const recording = state?.recording ?? null;
  return (
    <div className="page-inner narrow">
      <PageHead title={t("nav.kotib")} badge={t("kotib.badge")}>
        {rows &&
          rows.length > 0 &&
          (searching ? (
            <input
              type="text"
              className="history-search"
              placeholder={t("words.search")}
              aria-label={t("words.search")}
              autoFocus
              value={query}
              onChange={(event) => setQuery(event.target.value)}
              onBlur={() => query === "" && setSearching(false)}
            />
          ) : (
            <button type="button" className="icon-btn" aria-label={t("words.search")} title={t("words.search")} onClick={() => setSearching(true)}>
              <Search size={14} strokeWidth={1.6} />
            </button>
          ))}
        {recording === null ? (
          <button type="button" className="btn solid" disabled={starting || state === null || state.finishing !== null} onClick={() => void start()}>
            {t(starting ? "kotib.starting" : "kotib.start")}
          </button>
        ) : (
          <button type="button" className="btn solid" onClick={() => setOpen({ id: recording })}>
            <span className="live-dot" aria-hidden="true" />
            {t("kotib.recording")}
          </button>
        )}
      </PageHead>
      <p className="page-rule">{t("kotib.lead")}</p>
      {problem && (
        <p className="inline-problem" role="alert">
          {t(problem)}
        </p>
      )}
      {!found && calendar && <UpcomingMeetings events={calendar.events} onProblem={setProblem} />}
      {rows?.length === 0 && <p className="empty">{t("kotib.empty")}</p>}
      {found?.length === 0 && <p className="empty">{t("history.noMatch")}</p>}
      {found && found.length > 0 && <FoundList found={found} onOpen={setOpen} />}
      {!found && rows && rows.length > 0 && <MeetingList rows={rows} onOpen={(id) => setOpen({ id })} />}
      <div className="group meeting-detect">
        <ToggleRow label="kotib.detect" hint="kotib.detectHint" on={detect} onChange={onDetect} />
        <ToggleRow label="kotib.auto" hint="kotib.autoHint" on={auto} onChange={onAuto} />
        {calendar && <CalendarRows calendar={calendar} onChanged={readCalendar} remind={remind} onRemind={onRemind} />}
      </div>
    </div>
  );
}

function MeetingList({ rows, onOpen }: { rows: MeetingRow[]; onOpen: (id: number) => void }) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const now = new Date();
  return (
    <ul className="note-list">
      {rows.map((row) => (
        <li key={row.id}>
          <button type="button" className="note-card" onClick={() => onOpen(row.id)}>
            <span className="note-title">{row.title || t("kotib.untitled")}</span>
            <span className="note-preview">{row.preview || t("kotib.noText")}</span>
            <span className="note-when">
              {formatDay(dayKey(row.startedAt, now), locale, t)}, {formatTimeOfDay(row.startedAt)}
              {" · "}
              {row.endedAt === null ? t("kotib.recording") : clock(Math.round((row.endedAt - row.startedAt) / 1000))}
            </span>
          </button>
        </li>
      ))}
    </ul>
  );
}

const FOUND_ON: Record<Exclude<MeetingTab, "text">, MessageKey> = { notes: "kotib.notes", summary: "kotib.summary", ask: "kotib.ask" };

function Marked({ parts }: { parts: ExcerptPart[] }) {
  return parts.map((part, index) => (part.found ? <mark key={index}>{part.text}</mark> : part.text));
}

/** What the search found: opened, it shows the place with the words. */
function FoundList({ found, onOpen }: { found: MeetingFound[]; onOpen: (opening: Opening) => void }) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const now = new Date();
  return (
    <ul className="note-list meetings-found">
      {found.map((row) => {
        const { foundIn, startMs } = row;
        const place = startMs !== null ? clock(Math.floor(startMs / 1000)) : foundIn && foundIn !== "text" ? t(FOUND_ON[foundIn]) : null;
        return (
          <li key={row.id}>
            <button type="button" className="note-card" onClick={() => onOpen({ id: row.id, tab: foundIn ?? undefined, startMs })}>
              <span className="note-title">{row.title.length > 0 ? <Marked parts={row.title} /> : t("kotib.untitled")}</span>
              <span className="note-preview">
                {place && <span className="found-place">{place}</span>}
                {row.excerpt.length > 0 ? <Marked parts={row.excerpt} /> : t("kotib.noText")}
              </span>
              <span className="note-when">
                {formatDay(dayKey(row.startedAt, now), locale, t)}, {formatTimeOfDay(row.startedAt)}
              </span>
            </button>
          </li>
        );
      })}
    </ul>
  );
}

function MeetingView({ id, at, state, onPlans, onBack }: { id: number; at: Opening; state: MeetingState | null; onPlans: () => void; onBack: () => void }) {
  const t = useT();
  const [meeting, setMeeting] = useState<Meeting | null>(null);
  const [tab, setTab] = useState<MeetingTab>(at.tab ?? "text");
  const [jump, setJump] = useState<number | null>(at.startMs ?? null);
  const [copied, setCopied] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const [problem, setProblem] = useState(false);
  const live = state?.recording === id;
  const finishing = state?.finishing === id;

  // Only what was said, by whom, and when it ended: a title or a note being typed is not read back over.
  const readAgain = useCallback(() => {
    readMeeting(id).then(
      (found) => {
        if (!found) return onBack();
        setMeeting((old) => (old ? { ...old, turns: found.turns, people: found.people, guests: found.guests, endedAt: found.endedAt, summary: found.summary, answers: found.answers, title: old.title || found.title } : found));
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

  const { asking, ask } = useAsk(id, readAgain);
  const saveTitle = useSaver((title) => meetingSetTitle(id, title), setProblem);
  const saveNotes = useSaver((notes) => meetingSetNotes(id, notes), setProblem);

  if (!meeting) return problem ? <p className="inline-problem">{t("history.actionFailed")}</p> : null;

  const showInText = (startMs: number) => {
    setJump(startMs);
    setTab("text");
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
    <div className="page-inner narrow">
      <div className="meeting-top">
        <button type="button" className="btn" onClick={onBack}>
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
              <button
                type="button"
                className="btn"
                disabled={asking !== null || meeting.turns.length === 0}
                onClick={() => {
                  setTab("ask");
                  void ask("");
                }}
              >
                {t("kotib.missed")}
              </button>
              <button type="button" className="btn solid" onClick={() => void meetingStop()}>
                <Square size={12} strokeWidth={2} />
                {t("kotib.stop")}
              </button>
            </>
          )}
          {finishing && <span className="muted">{t("kotib.finishing")}</span>}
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
      <input
        type="text"
        className="meeting-title"
        value={meeting.title}
        maxLength={200}
        placeholder={t("kotib.untitled")}
        aria-label={t("kotib.titleLabel")}
        onChange={(event) => {
          setMeeting({ ...meeting, title: event.target.value });
          saveTitle(event.target.value);
        }}
      />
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
          { id: "ask", label: t("kotib.ask") },
        ]}
      />
      {tab === "ask" && <MeetingQuestions meeting={meeting} live={live} onPlans={onPlans} onAnswered={readAgain} onJump={showInText} />}
      {tab === "summary" && (
        <Summary
          meeting={meeting}
          ready={!live && !finishing}
          writing={state?.summarizing.includes(id) ?? false}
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
      {tab === "text" && <Transcript meeting={meeting} live={live} jump={jump} onJumped={() => setJump(null)} onRename={rename} onMerge={merge} />}
    </div>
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
function Summary({ meeting, ready, writing, onPlans, onMade, onJump }: { meeting: Meeting; ready: boolean; writing: boolean; onPlans: () => void; onMade: () => void; onJump: (startMs: number) => void }) {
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
  return (
    <div className="meeting-summary">
      {summary?.draft && (
        <p className="muted meeting-draft" role="status">
          {t(busy ? "kotib.draft" : "kotib.draftOnly")}
        </p>
      )}
      {summary && <SummaryBody summary={summary} onJump={onJump} />}
      {problem && (
        <p className="inline-problem" role="alert">
          {t(problem)}
        </p>
      )}
      <div className="meeting-make">
        <Select aria-label={t("kotib.kind")} title={t("kotib.kind")} value={chosen} disabled={busy} onChange={(event) => setTemplate(event.target.value as MeetingTemplate)}>
          {MEETING_TEMPLATES.map((kind) => (
            <option key={kind} value={kind}>
              {t(TEMPLATE_NAMES[kind])}
            </option>
          ))}
        </Select>
        <button type="button" className={summary && !summary.draft ? "btn" : "btn solid"} disabled={busy || !ready || meeting.turns.length === 0} onClick={() => void make()}>
          {t(busy ? "kotib.summaryMaking" : summary ? "kotib.summaryAgain" : "kotib.summaryMake")}
        </button>
        {locked && (
          <button type="button" className="btn soft" onClick={onPlans}>
            {t("kotib.plans")}
          </button>
        )}
        {!summary && <span className="muted">{t(ready ? "kotib.summaryNote" : "kotib.summaryNotReady")}</span>}
      </div>
    </div>
  );
}

function SummaryBody({ summary, onJump }: { summary: MeetingSummary; onJump: (startMs: number) => void }) {
  const t = useT();
  const at = (startMs: number) => (
    <button type="button" className="meeting-at" title={t("kotib.showInText")} onClick={() => onJump(startMs)}>
      {clock(Math.floor(startMs / 1000))}
    </button>
  );
  const points = (title: string, items: SummaryPoint[], key: string = title) =>
    items.length > 0 && (
      <section key={key}>
        <h2>{title}</h2>
        <ul>
          {items.map((item, index) => (
            <li key={index}>
              <span>{item.text}</span>
              {at(item.startMs)}
            </li>
          ))}
        </ul>
      </section>
    );
  return (
    <>
      <p className="meeting-tldr">{summary.tldr}</p>
      {points(t("kotib.decisions"), summary.decisions)}
      {summary.nextSteps.length > 0 && (
        <section>
          <h2>{t("kotib.nextSteps")}</h2>
          <ul>
            {summary.nextSteps.map((step, index) => (
              <li key={index}>
                <span>
                  {step.action}
                  {stepNote(step) && <small>{stepNote(step)}</small>}
                </span>
                {at(step.startMs)}
              </li>
            ))}
          </ul>
        </section>
      )}
      {summary.topics.map((topic, index) => points(topic.title, topic.points, `topic-${index}`))}
      {points(t("kotib.openQuestions"), summary.openQuestions)}
    </>
  );
}

/** How many colours there are for the others' names; after that they repeat. */
const WHO_COLOURS = 6;

function Transcript({
  meeting,
  live,
  jump,
  onJumped,
  onRename,
  onMerge,
}: {
  meeting: Meeting;
  live: boolean;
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
  if (blocks.length === 0) return <p className="empty">{t(live ? "kotib.listening" : "kotib.noText")}</p>;
  return (
    <div className="meeting-text" ref={text}>
      {blocks.map((block, index) => (
        <div
          key={`${block.side}-${block.startMs}`}
          ref={index === target ? found : undefined}
          className={`meeting-turn ${block.side}${index === target ? " found" : ""}`}
        >
          <span className="history-time">{clock(Math.floor(block.startMs / 1000))}</span>
          <div>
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
                className={`meeting-who who-${((block.person - 1) % WHO_COLOURS) + 1}`}
                title={t("kotib.personRename")}
                onClick={() => setEditing(block.startMs)}
              >
                {nameOf(block)}
              </button>
            )}
            <p>{block.text}</p>
          </div>
        </div>
      ))}
      <div ref={end} />
    </div>
  );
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
