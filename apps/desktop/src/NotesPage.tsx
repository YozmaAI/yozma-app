import { Search, Trash2 } from "lucide-react";
import { useCallback, useContext, useEffect, useMemo, useState } from "react";
import { withKeycap } from "./Keycap";
import { PageHead } from "./PageHead";
import { type Note, noteDelete, noteSave, notesList } from "./api";
import { formatDate, formatTimeOfDay } from "./format";
import { type Locale, LocaleContext, useT } from "./i18n";
import { shortcutLabel } from "./shortcut";
import { useLibraryChanges } from "./library-events";

const MAX_NOTE = 20_000;

/** Today a time, before that a date: the way the history says when. */
function when(ms: number, locale: Locale): string {
  const day = new Date(ms);
  const today = new Date();
  return day.toDateString() === today.toDateString() ? formatTimeOfDay(ms) : formatDate(ms, locale);
}

/**
 * Notes people keep for themselves. Writing here is dictating like anywhere else: with the cursor
 * in the box, holding the key types into it, so the page needs nothing of its own for the voice.
 */
export function NotesPage({ hotkey }: { hotkey: string }) {
  const t = useT();
  const [notes, setNotes] = useState<Note[]>([]);
  const [problem, setProblem] = useState<string | null>(null);
  const [draft, setDraft] = useState("");
  const [saving, setSaving] = useState(false);
  const [open, setOpen] = useState<number | null>(null);
  const [searching, setSearching] = useState(false);
  const [query, setQuery] = useState("");

  const refresh = useCallback(() => {
    notesList()
      .then((next) => {
        setNotes(next);
        setProblem(null);
      })
      .catch(() => setProblem(t("notes.readProblem")));
  }, [t]);

  useEffect(refresh, [refresh]);
  useLibraryChanges(refresh);

  const shown = useMemo(() => {
    const wanted = query.trim().toLocaleLowerCase();
    return wanted ? notes.filter((note) => note.body.toLocaleLowerCase().includes(wanted)) : notes;
  }, [notes, query]);

  const add = async () => {
    if (!draft.trim() || saving) return;
    setSaving(true);
    try {
      await noteSave(null, draft);
      setDraft("");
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
        <div className="note-compose-foot">
          <span className="muted">{withKeycap(t("notes.hint"), "plain", shortcutLabel(hotkey))}</span>
          <button type="submit" className="btn solid" disabled={!draft.trim() || saving}>
            {t("notes.save")}
          </button>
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
  const [confirming, setConfirming] = useState(false);
  const [title, ...rest] = note.body.trim().split(/\r?\n/);

  useEffect(() => {
    if (open) setBody(note.body);
    else setConfirming(false);
  }, [open, note.body]);

  const save = async () => {
    if (!body.trim()) return;
    try {
      if (body !== note.body) await noteSave(note.id, body);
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
    return (
      <li>
        <button type="button" className="note-card" onClick={onOpen}>
          <span className="note-title">{title}</span>
          {rest.length > 0 && <span className="note-preview">{rest.join(" ")}</span>}
          <span className="note-when">{when(note.updatedAt, locale)}</span>
        </button>
      </li>
    );
  }

  return (
    <li className="note-card editing">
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
      <div className="note-compose-foot">
        <button type="button" className={confirming ? "btn danger" : "icon-btn"} aria-label={t("notes.delete")} title={t("notes.delete")} onClick={() => (confirming ? void remove() : setConfirming(true))}>
          {confirming ? t("notes.deleteConfirm") : <Trash2 size={14} strokeWidth={1.6} />}
        </button>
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
