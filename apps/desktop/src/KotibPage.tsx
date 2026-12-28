import { AudioLines, CalendarPlus, CircleHelp, Search, Settings2 } from "lucide-react";
import { useCallback, useContext, useEffect, useRef, useState } from "react";
import { useAppEvent } from "./app-event";
import {
  MEETINGS_CHANGED,
  type ExcerptPart,
  type MeetingFound,
  type MeetingRow,
  type MeetingState,
  type SummaryLength,
  meetingStart,
  meetingState,
  meetings as readMeetings,
  meetingsFind,
} from "./api";
import { CalendarRows, ConnectDialog, UpcomingMeetings, useCalendar } from "./CalendarPanel";
import { clock } from "./files";
import { dayKey, formatDay, formatTimeOfDay } from "./format";
import { LocaleContext, type MessageKey, useT } from "./i18n";
import { KotibIntro, introSeen } from "./KotibIntro";
import { type MeetingTab, MeetingView, type Opening } from "./MeetingPage";
import { MeetingRecall } from "./MeetingRecall";
import { startProblem } from "./meetings";
import { PageHead } from "./PageHead";
import { usePlan } from "./AccountPanel";
import { AssistantRows } from "./AssistantRows";
import { Select } from "./Select";
import { ToggleRow } from "./SettingsPage";
import { MEETING_KEYS } from "./shortcut";

const FIND_AFTER_MS = 150;

/** Kotib: meetings written down on this computer, one side at a time. */
export function KotibPage({
  detect,
  onDetect,
  auto,
  onAuto,
  length,
  onLength,
  wishes,
  onWishes,
  mcp,
  onMcp,
  naming,
  onNaming,
  remind,
  onRemind,
  opened,
  onOpened,
  onPlans,
  onSync,
  onIntroduced,
}: {
  detect: boolean;
  onDetect: (on: boolean) => void;
  /** Whether every meeting is summed up as it ends. */
  auto: boolean;
  onAuto: (on: boolean) => void;
  /** How long summaries are, and what else is wanted of them. */
  length: SummaryLength;
  onLength: (length: SummaryLength) => void;
  wishes: string;
  onWishes: (wishes: string) => void;
  /** Whether the person's AI assistants may read the summaries. */
  mcp: boolean;
  onMcp: (on: boolean) => void;
  /** Whether a meeting without a name gets one as it ends. */
  naming: boolean;
  onNaming: (on: boolean) => void;
  /** Whether a card comes up a minute before a meeting in the calendar. */
  remind: boolean;
  onRemind: (on: boolean) => void;
  /** Opens the settings where the meetings are sent to the person's other computers. */
  onSync: () => void;
  /** A meeting to open right away, asked for outside this page. */
  opened: number | null;
  onOpened: () => void;
  onPlans: () => void;
  /** The introduction has been read, or passed over. */
  onIntroduced: () => void;
}) {
  const t = useT();
  const [state, setState] = useState<MeetingState | null>(null);
  const [rows, setRows] = useState<MeetingRow[] | null>(null);
  const [open, setOpen] = useState<Opening | null>(null);
  const [searching, setSearching] = useState(false);
  const [query, setQuery] = useState("");
  const [found, setFound] = useState<MeetingFound[] | null>(null);
  const [starting, setStarting] = useState(false);
  const [settings, setSettings] = useState(false);
  const [connecting, setConnecting] = useState(false);
  const [introducing, setIntroducing] = useState(() => !introSeen());
  const [problem, setProblem] = useState<MessageKey | null>(null);
  const [asking, setAsking] = useState(false);
  const seen = useRef(new Set<string>());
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
  // Not in the way of a meeting going on.
  if (introducing && state !== null && recording === null) {
    return (
      <KotibIntro
        onDone={() => {
          setIntroducing(false);
          onIntroduced();
        }}
      />
    );
  }
  // With one meeting its own page is the place to ask.
  const askable = rows !== null && rows.length > 1;
  return (
    <div className={`page-inner narrow${askable ? " with-dock" : ""}`}>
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
        <button type="button" className="icon-btn" aria-label={t("kotibIntro.again")} title={t("kotibIntro.again")} onClick={() => setIntroducing(true)}>
          <CircleHelp size={14} strokeWidth={1.6} />
        </button>
        <button type="button" className="icon-btn" aria-label={t("kotib.settings")} title={t("kotib.settings")} aria-expanded={settings} onClick={() => setSettings(!settings)}>
          <Settings2 size={14} strokeWidth={1.6} />
        </button>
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
      <p className="page-rule">
        {t("kotib.lead")} {t("kotib.keys", { keys: MEETING_KEYS })}
      </p>
      {problem && (
        <p className="inline-problem" role="alert">
          {t(problem)}
        </p>
      )}
      {settings && (
        <div className="group meeting-settings">
          <ToggleRow label="kotib.detect" hint="kotib.detectHint" on={detect} onChange={onDetect} />
          <ToggleRow label="kotib.autoName" hint="kotib.autoNameHint" on={naming} onChange={onNaming} />
          <ToggleRow label="kotib.auto" hint="kotib.autoHint" on={auto} onChange={onAuto} />
          <SummaryWishes length={length} onLength={onLength} wishes={wishes} onWishes={onWishes} onPlans={onPlans} />
          <AssistantRows on={mcp} onChange={onMcp} />
          <div className="group-row">
            <div>
              <h3>{t("kotib.sync")}</h3>
              <p>{t("kotib.syncHint")}</p>
            </div>
            <button type="button" className="btn wide" onClick={onSync}>
              {t("kotib.syncOpen")}
            </button>
          </div>
          {calendar && <CalendarRows calendar={calendar} onChanged={readCalendar} remind={remind} onRemind={onRemind} />}
        </div>
      )}
      {!found && calendar && <UpcomingMeetings events={calendar.events} onProblem={setProblem} />}
      {!found && !settings && calendar?.links.length === 0 && (
        <button type="button" className="calendar-invite" onClick={() => setConnecting(true)}>
          <CalendarPlus size={18} strokeWidth={1.5} />
          <span>
            <strong>{t("calendar.invite")}</strong>
            <small>{t("calendar.hint")}</small>
          </span>
        </button>
      )}
      {connecting && <ConnectDialog onAdded={readCalendar} onClose={() => setConnecting(false)} />}
      {rows?.length === 0 && (
        <div className="empty meeting-empty">
          <AudioLines size={28} strokeWidth={1.3} />
          <p>{t("kotib.empty")}</p>
        </div>
      )}
      {found?.length === 0 && <p className="empty">{t("history.noMatch")}</p>}
      {found && found.length > 0 && <FoundList found={found} onOpen={setOpen} />}
      {!found && rows && rows.length > 0 && <MeetingList rows={rows} naming={state?.naming ?? []} onOpen={(id) => setOpen({ id })} />}
      {askable && <MeetingRecall open={asking} onOpen={setAsking} seen={seen.current} meetings={rows.length} onPlans={onPlans} onMeeting={setOpen} />}
    </div>
  );
}

const LENGTH_NAMES: Record<SummaryLength, MessageKey> = { short: "kotib.lengthShort", normal: "kotib.lengthNormal", detailed: "kotib.lengthDetailed" };
const MAX_WISHES = 500;

/** For every summary from now on. Without Pro they are written as everybody's are, so there it opens the plans. */
function SummaryWishes({ length, onLength, wishes, onWishes, onPlans }: { length: SummaryLength; onLength: (length: SummaryLength) => void; wishes: string; onWishes: (wishes: string) => void; onPlans: () => void }) {
  const t = useT();
  const plan = usePlan();
  const locked = plan !== null && plan !== "pro" && plan !== "custom";
  const [written, setWritten] = useState(wishes);
  useEffect(() => setWritten(wishes), [wishes]);
  const save = () => {
    if (written.trim() !== wishes) onWishes(written.trim());
  };
  return (
    <>
      <div className="group-row">
        <div>
          <h3>{t("kotib.length")}</h3>
          <p>{t("kotib.lengthHint")}</p>
        </div>
        {locked ? (
          <button type="button" className="btn wide" onClick={onPlans}>
            {t("kotib.plans")}
          </button>
        ) : (
          <Select className="wide" aria-label={t("kotib.length")} value={length} onChange={(event) => onLength(event.target.value as SummaryLength)}>
            {(Object.keys(LENGTH_NAMES) as SummaryLength[]).map((one) => (
              <option key={one} value={one}>
                {t(LENGTH_NAMES[one])}
              </option>
            ))}
          </Select>
        )}
      </div>
      {!locked && (
        <div className="group-row stacked">
          <div>
            <h3>{t("kotib.wishes")}</h3>
            <p>{t("kotib.wishesHint")}</p>
          </div>
          <textarea className="field tall" rows={2} maxLength={MAX_WISHES} aria-label={t("kotib.wishes")} placeholder={t("kotib.wishesExample")} value={written} onChange={(event) => setWritten(event.target.value)} onBlur={save} />
        </div>
      )}
    </>
  );
}

/** Under the day they were on, the latest first. */
function MeetingList({ rows, naming, onOpen }: { rows: MeetingRow[]; naming: number[]; onOpen: (id: number) => void }) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const now = new Date();
  const days: { id: number; title: string; rows: MeetingRow[] }[] = [];
  for (const row of rows) {
    const day = dayKey(row.startedAt, now);
    const last = days[days.length - 1];
    if (last?.id === day.id) last.rows.push(row);
    else days.push({ id: day.id, title: formatDay(day, locale, t), rows: [row] });
  }
  return days.map((day) => (
    <section key={day.id} className="meeting-day">
      <h2>{day.title}</h2>
      <ul>
        {day.rows.map((row) => (
          <li key={row.id}>
            <button type="button" className="meeting-row" onClick={() => onOpen(row.id)}>
              <span className="meeting-tile" aria-hidden="true">
                {row.endedAt === null ? <span className="live-dot" /> : <AudioLines size={16} strokeWidth={1.6} />}
              </span>
              <span className="meeting-row-text">
                <span className={`meeting-row-title${row.title ? "" : " untitled"}${naming.includes(row.id) && !row.title ? " naming" : ""}`}>
                  {row.title || t(naming.includes(row.id) ? "kotib.naming" : "kotib.untitled")}
                </span>
                <span className="meeting-row-preview">{row.preview || t("kotib.noText")}</span>
              </span>
              <span className="meeting-row-when">
                <span>{formatTimeOfDay(row.startedAt)}</span>
                <span>{row.endedAt === null ? t("kotib.recording") : clock(Math.round((row.endedAt - row.startedAt) / 1000))}</span>
              </span>
            </button>
          </li>
        ))}
      </ul>
    </section>
  ));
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
