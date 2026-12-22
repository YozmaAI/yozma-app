import { listen } from "@tauri-apps/api/event";
import { ArrowLeft, Check, Copy, Square, Trash2 } from "lucide-react";
import { useCallback, useContext, useEffect, useRef, useState } from "react";
import { PageHead, Tabs } from "./PageHead";
import {
  MEETING_SAID,
  MEETINGS_CHANGED,
  type Meeting,
  type MeetingRow,
  type MeetingSaid,
  type MeetingState,
  copyText,
  meeting as readMeeting,
  meetingDelete,
  meetingSetNotes,
  meetingSetTitle,
  meetingStart,
  meetingState,
  meetingStop,
  meetings as readMeetings,
} from "./api";
import { clock } from "./files";
import { dayKey, formatDay, formatTimeOfDay } from "./format";
import { LocaleContext, type MessageKey, useT } from "./i18n";
import { blocksOf, meetingText, sideName, withTurn } from "./meetings";

const SAVE_AFTER_MS = 600;

const START_PROBLEMS: Record<string, MessageKey> = {
  busy: "kotib.problemBusy",
  no_sound: "kotib.problemNoSound",
};

/** Hears an event of the app for as long as the page is open. */
function useAppEvent<T>(name: string, heard: (payload: T) => void) {
  const latest = useRef(heard);
  latest.current = heard;
  useEffect(() => {
    let stop: (() => void) | undefined;
    let gone = false;
    listen<T>(name, (event) => latest.current(event.payload))
      .then((unlisten) => (gone ? unlisten() : (stop = unlisten)))
      .catch(() => {});
    return () => {
      gone = true;
      stop?.();
    };
  }, [name]);
}

/** Kotib: meetings written down on this computer, one side at a time. */
export function KotibPage() {
  const t = useT();
  const [state, setState] = useState<MeetingState | null>(null);
  const [rows, setRows] = useState<MeetingRow[] | null>(null);
  const [openId, setOpenId] = useState<number | null>(null);
  const [starting, setStarting] = useState(false);
  const [problem, setProblem] = useState<MessageKey | null>(null);

  const read = useCallback(() => {
    void meetingState().then(setState, () => undefined);
    void readMeetings().then(setRows, () => setProblem("history.actionFailed"));
  }, []);
  useEffect(read, [read]);
  useAppEvent(MEETINGS_CHANGED, read);

  const start = async () => {
    setStarting(true);
    setProblem(null);
    try {
      setOpenId(await meetingStart());
    } catch (error) {
      setProblem(START_PROBLEMS[String(error)] ?? "kotib.problemStart");
    }
    setStarting(false);
    read();
  };

  if (openId !== null) {
    return (
      <MeetingView
        key={openId}
        id={openId}
        state={state}
        onBack={() => {
          setOpenId(null);
          read();
        }}
      />
    );
  }

  const recording = state?.recording ?? null;
  return (
    <div className="page-inner narrow">
      <PageHead title={t("nav.kotib")} badge={t("kotib.badge")}>
        {recording === null ? (
          <button type="button" className="btn solid" disabled={starting || state === null || state.finishing !== null} onClick={() => void start()}>
            {t(starting ? "kotib.starting" : "kotib.start")}
          </button>
        ) : (
          <button type="button" className="btn solid" onClick={() => setOpenId(recording)}>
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
      {rows?.length === 0 && <p className="empty">{t("kotib.empty")}</p>}
      {rows && rows.length > 0 && <MeetingList rows={rows} onOpen={setOpenId} />}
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

function MeetingView({ id, state, onBack }: { id: number; state: MeetingState | null; onBack: () => void }) {
  const t = useT();
  const [meeting, setMeeting] = useState<Meeting | null>(null);
  const [tab, setTab] = useState<"text" | "notes">("text");
  const [copied, setCopied] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const [problem, setProblem] = useState(false);
  const live = state?.recording === id;
  const finishing = state?.finishing === id;

  // Only what was said and when it ended: a title or a note being typed is not read back over.
  const readAgain = useCallback(() => {
    readMeeting(id).then(
      (found) => {
        if (!found) return onBack();
        setMeeting((old) => (old ? { ...old, turns: found.turns, endedAt: found.endedAt } : found));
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

  const saveTitle = useSaver((title) => meetingSetTitle(id, title), setProblem);
  const saveNotes = useSaver((notes) => meetingSetNotes(id, notes), setProblem);

  if (!meeting) return problem ? <p className="inline-problem">{t("history.actionFailed")}</p> : null;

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
        ]}
      />
      {tab === "notes" ? (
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
      ) : (
        <Transcript meeting={meeting} live={live} />
      )}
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

function Transcript({ meeting, live }: { meeting: Meeting; live: boolean }) {
  const t = useT();
  const end = useRef<HTMLDivElement>(null);
  const blocks = blocksOf(meeting.turns);
  // New words come at the bottom; whoever scrolled up to read is left there.
  useEffect(() => {
    const mark = end.current;
    if (!live || !mark) return;
    if (mark.getBoundingClientRect().top < window.innerHeight + 240) mark.scrollIntoView({ block: "end" });
  }, [live, meeting.turns]);
  if (blocks.length === 0) return <p className="empty">{t(live ? "kotib.listening" : "kotib.noText")}</p>;
  return (
    <div className="meeting-text">
      {blocks.map((block) => (
        <div key={`${block.side}-${block.startMs}`} className={`meeting-turn ${block.side}`}>
          <span className="history-time">{clock(Math.floor(block.startMs / 1000))}</span>
          <div>
            <span className="meeting-who">{sideName(block.side, t)}</span>
            <p>{block.text}</p>
          </div>
        </div>
      ))}
      <div ref={end} />
    </div>
  );
}
