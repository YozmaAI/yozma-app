import { Bell, Pin, PinOff, Repeat, Search, Trash2, X } from "lucide-react";
import { useCallback, useContext, useEffect, useMemo, useRef, useState } from "react";
import { withKeycap } from "./Keycap";
import { PageHead } from "./PageHead";
import { type Note, type NoteMeta, noteDelete, noteSave, noteSetMeta, noteSpokenTime, notesList } from "./api";
import { formatDate, formatTimeOfDay } from "./format";
import { type Locale, LocaleContext, useT } from "./i18n";
import { shortcutLabel } from "./shortcut";
import { useLibraryChanges } from "./library-events";
import {
  type ReminderChoice,
  arrangeNotes,
  describeReminder,
  fromInputValue,
  fromSpoken,
  localNow,
  quickChoices,
  reminderOf,
  reminderState,
  toInputValue,
} from "./reminders";

const MAX_NOTE = 20_000;
/** A pause in typing or speaking before the words are read for a time. */
const HEAR_AFTER_MS = 400;

/** Today a time, before that a date: the way the history says when. */
function when(ms: number, locale: Locale): string {
  const day = new Date(ms);
  const today = new Date();
  return day.toDateString() === today.toDateString() ? formatTimeOfDay(ms) : formatDate(ms, locale);
}

const metaOf = (note: Note): NoteMeta => ({ remindAt: note.remindAt, repeat: note.repeat, done: note.done, pinned: note.pinned });

const sameChoice = (a: ReminderChoice | null, b: ReminderChoice | null) => a?.at === b?.at && a?.repeat === b?.repeat;

/**
 * A time said in the words, read by the core a moment after they stop changing. Only offered: the
 * person sets it with one press, and can change it after.
 */
function useHeardTime(text: string, wanted: boolean): ReminderChoice | null {
  const [heard, setHeard] = useState<ReminderChoice | null>(null);
  useEffect(() => {
    if (!wanted || !text.trim()) {
      setHeard(null);
      return;
    }
    let gone = false;
    const timer = setTimeout(() => {
      noteSpokenTime(text, localNow(new Date()))
        .then((spoken) => {
          if (gone) return;
          const choice = spoken ? fromSpoken(spoken) : null;
          // A time already gone by is no reminder.
          setHeard(choice && choice.at > Date.now() ? choice : null);
        })
        .catch(() => !gone && setHeard(null));
    }, HEAR_AFTER_MS);
    return () => {
      gone = true;
      clearTimeout(timer);
    };
  }, [text, wanted]);
  return heard;
}

/**
 * Notes people keep for themselves. Writing here is dictating like anywhere else: with the cursor
 * in the box, holding the key types into it, so the page needs nothing of its own for the voice.
 * A note can remind at a time, again each day or week, be ticked off and kept on top.
 *
 * `reveal` is a note to open, as after a click on its reminder.
 */
export function NotesPage({ hotkey, reveal, onRevealed }: { hotkey: string; reveal?: number | null; onRevealed?: () => void }) {
  const t = useT();
  const [notes, setNotes] = useState<Note[]>([]);
  const [loaded, setLoaded] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [draft, setDraft] = useState("");
  const [reminder, setReminder] = useState<ReminderChoice | null>(null);
  const [picking, setPicking] = useState(false);
  const [dismissed, setDismissed] = useState<ReminderChoice | null>(null);
  const [saving, setSaving] = useState(false);
  const [open, setOpen] = useState<number | null>(null);
  const [searching, setSearching] = useState(false);
  const [query, setQuery] = useState("");

  const refresh = useCallback(() => {
    notesList()
      .then((next) => {
        setNotes(next);
        setLoaded(true);
        setProblem(null);
      })
      .catch(() => setProblem(t("notes.readProblem")));
  }, [t]);

  useEffect(refresh, [refresh]);
  useLibraryChanges(refresh);

  useEffect(() => {
    if (reveal == null || !loaded) return;
    if (notes.some((note) => note.id === reveal)) {
      setQuery("");
      setSearching(false);
      setOpen(reveal);
    }
    onRevealed?.();
  }, [reveal, loaded, notes, onRevealed]);

  const heard = useHeardTime(draft, reminder === null);
  const offer = heard && !sameChoice(heard, dismissed) ? heard : null;

  const shown = useMemo(() => {
    const wanted = query.trim().toLocaleLowerCase();
    const found = wanted ? notes.filter((note) => note.body.toLocaleLowerCase().includes(wanted)) : notes;
    return arrangeNotes(found);
  }, [notes, query]);

  const add = async () => {
    if (!draft.trim() || saving) return;
    setSaving(true);
    try {
      const id = await noteSave(null, draft);
      if (reminder) await noteSetMeta(id, { remindAt: reminder.at, repeat: reminder.repeat, done: false, pinned: false });
      setDraft("");
      setReminder(null);
      setPicking(false);
      setDismissed(null);
      refresh();
    } catch {
      setProblem(t("notes.saveProblem"));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="page-inner narrow">
      <PageHead title={t("nav.notes")}>
        {notes.length > 0 &&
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
            <button type="button" className="icon-btn" aria-label={t("words.search")} onClick={() => setSearching(true)}>
              <Search size={14} strokeWidth={1.6} />
            </button>
          ))}
      </PageHead>
      <div className="page-rule" />
      {problem && (
        <p className="problem" role="alert">
          {problem}
        </p>
      )}
      <form
        className="note-compose"
        onSubmit={(event) => {
          event.preventDefault();
          void add();
        }}
      >
        <textarea
          className="note-field"
          rows={3}
          maxLength={MAX_NOTE}
          placeholder={t("notes.placeholder")}
          aria-label={t("notes.placeholder")}
          value={draft}
          onChange={(event) => setDraft(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
              event.preventDefault();
              void add();
            }
          }}
        />
        {offer && <HeardOffer choice={offer} onUse={() => setReminder(offer)} onDismiss={() => setDismissed(offer)} />}
        {(picking || reminder) && <ReminderPicker value={reminder} onChange={setReminder} onClose={() => setPicking(false)} />}
        <div className="note-compose-foot">
          <span className="muted">{withKeycap(t("notes.hint"), "plain", shortcutLabel(hotkey))}</span>
          <div className="row-actions">
            {!picking && !reminder && (
              <button type="button" className="icon-btn" aria-label={t("notes.remind")} title={t("notes.remind")} onClick={() => setPicking(true)}>
                <Bell size={14} strokeWidth={1.6} />
              </button>
            )}
            <button type="submit" className="btn solid" disabled={!draft.trim() || saving}>
              {t("notes.save")}
            </button>
          </div>
        </div>
      </form>
      {notes.length === 0 && !problem && <p className="empty">{t("notes.empty")}</p>}
      {shown.length > 0 && (
        <ul className="note-list">
          {shown.map((note) => (
            <NoteCard
              key={note.id}
              note={note}
              open={open === note.id}
              onOpen={() => setOpen(note.id)}
              onClose={() => setOpen(null)}
              onChanged={refresh}
              onProblem={setProblem}
            />
          ))}
        </ul>
      )}
      {shown.length === 0 && query !== "" && <p className="empty">{t("history.noMatch")}</p>}
    </div>
  );
}

/** "The note says a time: tomorrow, 09:00", with one press to remind then. */
function HeardOffer({ choice, onUse, onDismiss }: { choice: ReminderChoice; onUse: () => void; onDismiss: () => void }) {
  const t = useT();
  const locale = useContext(LocaleContext);
  return (
    <div className="note-heard">
      <Bell size={13} strokeWidth={1.6} aria-hidden="true" />
      <span>{t("notes.heard", { when: describeReminder(choice, new Date(), locale, t) })}</span>
      <button type="button" className="chip" onClick={onUse}>
        {t("notes.useHeard")}
      </button>
      <button type="button" className="icon-btn" aria-label={t("notes.cancel")} title={t("notes.cancel")} onClick={onDismiss}>
        <X size={13} strokeWidth={1.6} />
      </button>
    </div>
  );
}

/** The quick choices while there is no reminder; the time and how often once there is one. */
function ReminderPicker({ value, onChange, onClose }: { value: ReminderChoice | null; onChange: (next: ReminderChoice | null) => void; onClose?: () => void }) {
  const t = useT();
  if (value === null) {
    const label = { hour: "notes.remindHour", evening: "notes.remindEvening", morning: "notes.remindMorning" } as const;
    const choices = quickChoices(new Date());
    return (
      <div className="note-remind">
        <Bell size={13} strokeWidth={1.6} aria-hidden="true" />
        {choices.map((choice) => (
          <button key={choice.id} type="button" className="chip" onClick={() => onChange({ at: choice.at, repeat: null })}>
            {t(label[choice.id])}
          </button>
        ))}
        <button type="button" className="chip" onClick={() => onChange({ at: choices.at(-1)?.at ?? Date.now() + 60 * 60_000, repeat: null })}>
          {t("notes.remindPick")}
        </button>
        {onClose && (
          <button type="button" className="icon-btn" aria-label={t("notes.cancel")} title={t("notes.cancel")} onClick={onClose}>
            <X size={13} strokeWidth={1.6} />
          </button>
        )}
      </div>
    );
  }
  return (
    <div className="note-remind">
      <Bell size={13} strokeWidth={1.6} aria-hidden="true" />
      <input
        type="datetime-local"
        className="note-remind-time"
        aria-label={t("notes.remind")}
        value={toInputValue(value.at)}
        onChange={(event) => {
          const at = fromInputValue(event.target.value);
          if (at !== null) onChange({ ...value, at });
        }}
      />
      <select
        className="note-remind-repeat"
        aria-label={t("notes.repeat")}
        value={value.repeat ?? "none"}
        onChange={(event) => onChange({ ...value, repeat: event.target.value === "none" ? null : (event.target.value as "daily" | "weekly") })}
      >
        <option value="none">{t("notes.repeatNone")}</option>
        <option value="daily">{t("notes.repeatDaily")}</option>
        <option value="weekly">{t("notes.repeatWeekly")}</option>
      </select>
      <button
        type="button"
        className="icon-btn"
        aria-label={t("notes.remindOff")}
        title={t("notes.remindOff")}
        onClick={() => {
          onChange(null);
          onClose?.();
        }}
      >
        <X size={13} strokeWidth={1.6} />
      </button>
    </div>
  );
}

interface NoteCardProps {
  note: Note;
  open: boolean;
  onOpen: () => void;
  onClose: () => void;
  onChanged: () => void;
  onProblem: (message: string) => void;
}

/** Closed it shows the start of the note; opened it is the note itself, to change in place. */
function NoteCard({ note, open, onOpen, onClose, onChanged, onProblem }: NoteCardProps) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const [body, setBody] = useState(note.body);
  const [reminder, setReminder] = useState<ReminderChoice | null>(reminderOf(note));
  const [picking, setPicking] = useState(false);
  const [pinned, setPinned] = useState(note.pinned);
  const [dismissed, setDismissed] = useState<ReminderChoice | null>(null);
  const [confirming, setConfirming] = useState(false);
  const item = useRef<HTMLLIElement>(null);
  const [title, ...rest] = note.body.trim().split(/\r?\n/);
  const heard = useHeardTime(open ? body : "", open && reminder === null);
  const offer = heard && !sameChoice(heard, dismissed) ? heard : null;

  useEffect(() => {
    if (open) {
      setBody(note.body);
      setReminder(reminderOf(note));
      setPinned(note.pinned);
      item.current?.scrollIntoView({ block: "nearest" });
    } else {
      setConfirming(false);
      setPicking(false);
      setDismissed(null);
    }
    // Only when it opens or closes: what is being changed stays while the list reads again.
  }, [open]);

  const setMeta = async (meta: NoteMeta) => {
    try {
      await noteSetMeta(note.id, meta);
      onChanged();
    } catch {
      onProblem(t("notes.saveProblem"));
    }
  };

  const save = async () => {
    if (!body.trim()) return;
    try {
      if (body !== note.body) await noteSave(note.id, body);
      const meta: NoteMeta = { ...metaOf(note), remindAt: reminder?.at ?? null, repeat: reminder?.repeat ?? null, pinned };
      // A new time for a ticked-off note means it is not done yet.
      if (!sameChoice(reminder, reminderOf(note)) && reminder !== null) meta.done = false;
      if (meta.remindAt !== note.remindAt || meta.repeat !== note.repeat || meta.pinned !== note.pinned || meta.done !== note.done) {
        await noteSetMeta(note.id, meta);
      }
      onClose();
      onChanged();
    } catch {
      onProblem(t("notes.saveProblem"));
    }
  };

  const remove = async () => {
    try {
      await noteDelete(note.id);
      onClose();
      onChanged();
    } catch {
      onProblem(t("notes.saveProblem"));
    }
  };

  if (!open) {
    const state = reminderState(note, Date.now());
    const current = reminderOf(note);
    return (
      <li className={note.done ? "note-item done" : "note-item"}>
        <input
          type="checkbox"
          className="note-done"
          aria-label={t("notes.done")}
          title={t("notes.done")}
          checked={note.done}
          onChange={() => void setMeta({ ...metaOf(note), done: !note.done })}
        />
        <button type="button" className="note-card" onClick={onOpen}>
          <span className="note-title">
            {note.pinned && <Pin size={12} strokeWidth={1.8} className="note-pin" aria-label={t("notes.pin")} />}
            {title}
          </span>
          {rest.length > 0 && <span className="note-preview">{rest.join(" ")}</span>}
          {state !== "none" && current && (
            <span className={state === "past" ? "note-reminder past" : "note-reminder"}>
              {current.repeat ? <Repeat size={11} strokeWidth={1.8} aria-hidden="true" /> : <Bell size={11} strokeWidth={1.8} aria-hidden="true" />}
              {state === "past" ? t("notes.remindPast") : describeReminder(current, new Date(), locale, t)}
            </span>
          )}
          <span className="note-when">{when(note.updatedAt, locale)}</span>
        </button>
      </li>
    );
  }

  return (
    <li className="note-card editing" ref={item}>
      <textarea
        className="note-field"
        rows={Math.min(14, Math.max(4, body.split("\n").length + 1))}
        maxLength={MAX_NOTE}
        autoFocus
        aria-label={t("notes.edit")}
        value={body}
        onChange={(event) => setBody(event.target.value)}
        onKeyDown={(event) => {
          if (event.key === "Escape") onClose();
          if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
            event.preventDefault();
            void save();
          }
        }}
      />
      {offer && <HeardOffer choice={offer} onUse={() => setReminder(offer)} onDismiss={() => setDismissed(offer)} />}
      {(picking || reminder) && <ReminderPicker value={reminder} onChange={setReminder} onClose={() => setPicking(false)} />}
      <div className="note-compose-foot">
        <div className="row-actions">
          <button type="button" className={confirming ? "btn danger" : "icon-btn"} aria-label={t("notes.delete")} title={t("notes.delete")} onClick={() => (confirming ? void remove() : setConfirming(true))}>
            {confirming ? t("notes.deleteConfirm") : <Trash2 size={14} strokeWidth={1.6} />}
          </button>
          <button
            type="button"
            className="icon-btn"
            aria-label={pinned ? t("notes.unpin") : t("notes.pin")}
            title={pinned ? t("notes.unpin") : t("notes.pin")}
            aria-pressed={pinned}
            onClick={() => setPinned(!pinned)}
          >
            {pinned ? <PinOff size={14} strokeWidth={1.6} /> : <Pin size={14} strokeWidth={1.6} />}
          </button>
          {!picking && !reminder && (
            <button type="button" className="icon-btn" aria-label={t("notes.remind")} title={t("notes.remind")} onClick={() => setPicking(true)}>
              <Bell size={14} strokeWidth={1.6} />
            </button>
          )}
        </div>
        <div className="row-actions">
          <button type="button" className="btn" onClick={onClose}>
            {t("notes.cancel")}
          </button>
          <button type="button" className="btn solid" disabled={!body.trim()} onClick={() => void save()}>
            {t("notes.save")}
          </button>
        </div>
      </div>
    </li>
  );
}
