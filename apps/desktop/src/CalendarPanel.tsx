import { useCallback, useContext, useEffect, useRef, useState } from "react";
import { useAppEvent } from "./app-event";
import { CALENDAR_CHANGED, type CalendarEvent, type CalendarLink, type CalendarState, MAX_CALENDARS, calendarAdd, calendarJoin, calendarRemove, calendarState } from "./api";
import { LocaleContext, type MessageKey, useT } from "./i18n";
import { LINK_PROBLEMS, connectProblem, eventWhen, goingOn, guestsShort } from "./meetings";
import { ToggleRow } from "./SettingsPage";

/** So many meetings are shown until all are asked for. */
const FIRST_SHOWN = 4;
const LOOK_AT_CLOCK_MS = 15_000;

/** The connected calendars and what is in them; null until the app has answered. */
export function useCalendar() {
  const [calendar, setCalendar] = useState<CalendarState | null>(null);
  const read = useCallback(() => void calendarState().then(setCalendar, () => undefined), []);
  useEffect(read, [read]);
  useAppEvent(CALENDAR_CHANGED, read);
  return { calendar, read };
}

/** The meetings of the coming days, those going on now first. */
export function UpcomingMeetings({ events, onProblem }: { events: CalendarEvent[]; onProblem: (problem: MessageKey | null) => void }) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const [all, setAll] = useState(false);
  // The app speaks up when the calendar changes, not when a meeting begins or ends.
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    setNow(Date.now());
    const timer = setInterval(() => setNow(Date.now()), LOOK_AT_CLOCK_MS);
    return () => clearInterval(timer);
  }, [events]);

  const coming = events.filter((event) => event.endAt > now || event.startAt > now);
  if (coming.length === 0) return null;
  const join = (id: string) => {
    onProblem(null);
    calendarJoin(id).catch(() => onProblem("calendar.joinFailed"));
  };
  return (
    <section className="upcoming" aria-labelledby="upcoming-title">
      <div className="upcoming-head">
        <h2 id="upcoming-title">{t("calendar.upcoming")}</h2>
        {coming.length > FIRST_SHOWN && (
          <button type="button" className="btn link" aria-expanded={all} onClick={() => setAll(!all)}>
            {all ? t("calendar.fewer") : t("calendar.all", { count: coming.length })}
          </button>
        )}
      </div>
      <ul className="group">
        {(all ? coming : coming.slice(0, FIRST_SHOWN)).map((event) => {
          const title = event.title.trim() || t("kotib.untitled");
          return (
            <li key={event.id} className="group-row">
              <p className="upcoming-when">
                {eventWhen(event, new Date(now), locale, t)}
                {goingOn(event, now) && <span className="badge soft">{t("calendar.now")}</span>}
              </p>
              <div className="upcoming-what">
                <h3 title={title}>{title}</h3>
                {event.guests.length > 0 && <p title={event.guests.join(", ")}>{guestsShort(event.guests, t)}</p>}
              </div>
              {event.canJoin && (
                <button type="button" className="btn soft" aria-label={`${t("calendar.join")}: ${title}`} onClick={() => join(event.id)}>
                  {t("calendar.join")}
                </button>
              )}
            </li>
          );
        })}
      </ul>
    </section>
  );
}

/** Rows of the page's settings: the calendars, connecting one, and the reminder. */
export function CalendarRows({ calendar, onChanged, remind, onRemind }: { calendar: CalendarState; onChanged: () => void; remind: boolean; onRemind: (on: boolean) => void }) {
  const t = useT();
  const [connecting, setConnecting] = useState(false);
  const row = useRef<HTMLDivElement>(null);
  const { links, reading } = calendar;
  // What was pressed is gone by now: the keyboard goes on from the row itself.
  const refocus = () => (row.current?.querySelector("button") ?? row.current)?.focus();
  return (
    <>
      <div className="group-row" ref={row} tabIndex={-1}>
        <div>
          <h3>{t("calendar.title")}</h3>
          <p role="status">{t(reading && links.length > 0 ? "calendar.reading" : "calendar.hint")}</p>
        </div>
        {links.length < MAX_CALENDARS && (
          <button type="button" className="btn" onClick={() => setConnecting(true)}>
            {t(links.length === 0 ? "calendar.connect" : "calendar.another")}
          </button>
        )}
      </div>
      {links.map((link) => (
        <LinkRow
          key={link.id}
          link={link}
          onRemoved={() => {
            onChanged();
            refocus();
          }}
        />
      ))}
      {links.length > 0 && <ToggleRow label="calendar.remind" hint="calendar.remindHint" on={remind} onChange={onRemind} />}
      {connecting && (
        <ConnectDialog
          onAdded={onChanged}
          onClose={() => {
            setConnecting(false);
            refocus();
          }}
        />
      )}
    </>
  );
}

function LinkRow({ link, onRemoved }: { link: CalendarLink; onRemoved: () => void }) {
  const t = useT();
  const [confirming, setConfirming] = useState(false);
  const [removing, setRemoving] = useState(false);
  const [failed, setFailed] = useState(false);
  const name = link.name.trim() || link.host;
  const problem: MessageKey | null = failed ? "history.actionFailed" : link.problem && LINK_PROBLEMS[link.problem];
  const remove = async () => {
    setRemoving(true);
    setFailed(false);
    try {
      await calendarRemove(link.id);
      onRemoved();
    } catch {
      setFailed(true);
      setRemoving(false);
      setConfirming(false);
    }
  };
  return (
    <div className="group-row">
      <div className="calendar-link">
        <h3 title={name}>{name}</h3>
        {problem ? <p className="inline-problem">{t(problem)}</p> : <p>{name === link.host ? t("calendar.connected") : link.host}</p>}
      </div>
      {/* Keys, or the second would be the first with other words, and never take the focus. */}
      {confirming ? (
        <button key="sure" type="button" className="btn soft" autoFocus disabled={removing} onClick={() => void remove()} onBlur={() => !removing && setConfirming(false)}>
          {t("calendar.disconnectConfirm")}
        </button>
      ) : (
        <button key="ask" type="button" className="btn" aria-label={`${t("calendar.disconnect")}: ${name}`} onClick={() => setConfirming(true)}>
          {t("calendar.disconnect")}
        </button>
      )}
    </div>
  );
}

const GOOGLE_STEPS = ["calendar.google1", "calendar.google2", "calendar.google3", "calendar.google4"] as const;

/** Where to find the link, and a field for it. The link opens the whole calendar, so nothing but the app gets it. */
export function ConnectDialog({ onAdded, onClose }: { onAdded: () => void; onClose: () => void }) {
  const t = useT();
  const [link, setLink] = useState("");
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<MessageKey | null>(null);
  const ready = link.trim() !== "" && !busy;
  // Closed halfway, it would still be added a moment later: there is an answer to wait for.
  const close = () => !busy && onClose();
  const latest = useRef(close);
  latest.current = close;
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") latest.current();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const add = async () => {
    setBusy(true);
    setProblem(null);
    try {
      await calendarAdd(link.trim());
      onAdded();
      onClose();
    } catch (error) {
      setProblem(connectProblem(error));
      setBusy(false);
    }
  };

  return (
    <div
      className="scrim"
      role="dialog"
      aria-modal="true"
      aria-label={t("calendar.connectTitle")}
      onClick={(event) => event.target === event.currentTarget && close()}
    >
      <form
        className="dialog wide calendar-dialog"
        onSubmit={(event) => {
          event.preventDefault();
          if (ready) void add();
        }}
      >
        <h2>{t("calendar.connectTitle")}</h2>
        <h3>Google</h3>
        <ol>
          {GOOGLE_STEPS.map((step) => (
            <li key={step}>{t(step)}</li>
          ))}
        </ol>
        <h3>Outlook</h3>
        <p>{t("calendar.outlook")}</p>
        <label className="field-label">
          {t("calendar.link")}
          <input
            type="text"
            className="field"
            placeholder="https://"
            autoFocus
            autoComplete="off"
            spellCheck={false}
            readOnly={busy}
            value={link}
            onChange={(event) => {
              setLink(event.target.value);
              setProblem(null);
            }}
          />
        </label>
        {problem && (
          <p className="inline-problem" role="alert">
            {t(problem)}
          </p>
        )}
        <p className="group-note">{t("calendar.secret")}</p>
        <div className="dialog-actions">
          <button type="button" className="btn" disabled={busy} onClick={close}>
            {t("dialog.cancel")}
          </button>
          <button type="submit" className="btn solid" disabled={!ready}>
            {t(busy ? "calendar.connecting" : "calendar.connect")}
          </button>
        </div>
      </form>
    </div>
  );
}
