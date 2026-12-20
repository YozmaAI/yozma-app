import { ArrowRight, Pencil, Search, Trash2, X } from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";
import { Art } from "./Art";
import { PageHead } from "./PageHead";
import { Select } from "./Select";
import { type Snippet, snippetDelete, snippetSave, snippetsList } from "./api";
import { useT } from "./i18n";
import { useLibraryChanges } from "./library-events";

const MAX_BODY = 4000;

type Order = "newest" | "abc";

/**
 * One snippet a line: `trigger → text`, `trigger | text` or a tab between them, as a list copied
 * from a spreadsheet would have. Lines that are neither are skipped.
 */
export function parseSnippets(text: string): { trigger: string; body: string }[] {
  return text
    .split(/\r?\n/)
    .map((line) => line.split(/\s*(?:→|->|\||\t)\s*/))
    .filter((parts) => parts.length >= 2)
    .map(([trigger, ...rest]) => ({ trigger: (trigger ?? "").trim(), body: rest.join(" | ").trim() }))
    .filter((pair) => pair.trigger !== "" && pair.body !== "" && pair.trigger.length <= 64 && pair.body.length <= MAX_BODY);
}

export function SnippetsPage() {
  const t = useT();
  const [snippets, setSnippets] = useState<Snippet[]>([]);
  const [problem, setProblem] = useState<string | null>(null);
  const [editing, setEditing] = useState<Snippet | "new" | null>(null);
  const [searching, setSearching] = useState(false);
  const [query, setQuery] = useState("");
  const [order, setOrder] = useState<Order>("newest");
  const [importing, setImporting] = useState(false);

  const refresh = useCallback(() => {
    snippetsList()
      .then((next) => {
        setSnippets(next);
        setProblem(null);
      })
      .catch(() => setProblem(t("words.readProblem")));
  }, [t]);

  useEffect(refresh, [refresh]);
  useLibraryChanges(refresh);

  const shown = useMemo(() => {
    const wanted = query.trim().toLocaleLowerCase();
    const found = wanted ? snippets.filter((snippet) => snippet.trigger.toLocaleLowerCase().includes(wanted) || snippet.body.toLocaleLowerCase().includes(wanted)) : snippets;
    return [...found].sort((a, b) => (order === "abc" ? a.trigger.localeCompare(b.trigger) : b.id - a.id));
  }, [snippets, query, order]);

  const remove = async (id: number) => {
    try {
      await snippetDelete(id);
      refresh();
    } catch {
      setProblem(t("words.saveProblem"));
    }
  };

  return (
    <div className="page-inner narrow">
      <PageHead title={t("nav.snippets")}>
        {snippets.length > 0 &&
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
        <button type="button" className="btn solid" onClick={() => setImporting(true)}>
          {t("words.import")}
        </button>
        <button type="button" className="btn solid" onClick={() => setEditing("new")}>
          {t("words.addNew")}
        </button>
      </PageHead>
      <div className="page-rule" />
      {problem && (
        <p className="problem" role="alert">
          {problem}
        </p>
      )}
      {/* Always on top, as the reference has it: what a snippet is for, with examples. */}
      {(
        <section className="banner tall-banner">
          <Art name="banner-snippets.webp" />
          <h2>{t("snippets.bannerTitle")}</h2>
          <p>{t("snippets.bannerBody")}</p>
          <p className="muted">{t("snippets.bannerLoose")}</p>
          <ul className="snippet-examples">
            {(["snippets.example1", "snippets.example2", "snippets.example3"] as const).map((key) => {
              const [trigger, body] = t(key).split("|");
              return (
                <li key={key}>
                  <em className="glass-chip">“{trigger}”</em>
                  <ArrowRight size={12} strokeWidth={1.6} />
                  <span className="glass-chip">{body}</span>
                </li>
              );
            })}
          </ul>
          {snippets.length === 0 && (
            <button type="button" className="btn" onClick={() => setEditing("new")}>
              {t("snippets.add")}
            </button>
          )}
        </section>
      )}
      {snippets.length > 1 && (
        <div className="list-tools">
          <Select aria-label={t("snippets.sort")} value={order} onChange={(event) => setOrder(event.target.value as Order)}>
            <option value="newest">{t("snippets.sortNewest")}</option>
            <option value="abc">{t("snippets.sortAbc")}</option>
          </Select>
        </div>
      )}
      {shown.length > 0 && (
        <ul className="word-list snippet-list">
          {shown.map((snippet) => (
            <li key={snippet.id}>
              <span className="word-term">{snippet.trigger}</span>
              <ArrowRight size={12} strokeWidth={1.6} className="muted" aria-hidden="true" />
              <span className="word-forms muted snippet-body selectable">{snippet.body}</span>
              <button type="button" className="icon-btn row-delete" aria-label={t("settings.change")} onClick={() => setEditing(snippet)}>
                <Pencil size={14} strokeWidth={1.6} />
              </button>
              <button type="button" className="icon-btn row-delete" aria-label={t("words.delete")} onClick={() => void remove(snippet.id)}>
                <Trash2 size={14} strokeWidth={1.6} />
              </button>
            </li>
          ))}
        </ul>
      )}
      {shown.length === 0 && query !== "" && <p className="empty">{t("history.noMatch")}</p>}
      {editing && <SnippetDialog snippet={editing === "new" ? null : editing} onClose={() => setEditing(null)} onSaved={refresh} />}
      {importing && <ImportSnippetsDialog onClose={() => setImporting(false)} onSaved={refresh} />}
    </div>
  );
}

function SnippetDialog({ snippet, onClose, onSaved }: { snippet: Snippet | null; onClose: () => void; onSaved: () => void }) {
  const t = useT();
  const [trigger, setTrigger] = useState(snippet?.trigger ?? "");
  const [body, setBody] = useState(snippet?.body ?? "");
  const [problem, setProblem] = useState(false);
  const ready = trigger.trim() !== "" && body.trim() !== "";

  const save = async () => {
    try {
      await snippetSave(snippet?.id ?? null, trigger.trim(), body);
      onSaved();
      onClose();
    } catch {
      setProblem(true);
    }
  };

  return (
    <div className="scrim" role="dialog" aria-modal="true" aria-label={t("snippets.add")} onClick={(event) => event.target === event.currentTarget && onClose()}>
      <form
        className="dialog wide"
        onSubmit={(event) => {
          event.preventDefault();
          if (ready) void save();
        }}
      >
        <button type="button" className="icon-btn dialog-close" aria-label={t("window.close")} onClick={onClose}>
          <X size={15} strokeWidth={1.6} />
        </button>
        <h2>{t("snippets.add")}</h2>
        <label className="field-label">
          {t("snippets.trigger")}
          <input type="text" className="field" maxLength={64} placeholder={t("snippets.triggerHint")} autoFocus value={trigger} onChange={(event) => setTrigger(event.target.value)} />
        </label>
        <label className="field-label">
          {t("snippets.body")}
          <textarea className="field tall" rows={6} maxLength={MAX_BODY} value={body} onChange={(event) => setBody(event.target.value)} />
        </label>
        <p className="group-note">{t("snippets.count", { used: body.length, max: MAX_BODY })}</p>
        {problem && (
          <p className="inline-problem" role="alert">
            {t("snippets.invalid")}
          </p>
        )}
        <div className="dialog-actions">
          <button type="button" className="btn" onClick={onClose}>
            {t("dialog.cancel")}
          </button>
          <button type="submit" className="btn solid" disabled={!ready}>
            {t("dialog.save")}
          </button>
        </div>
      </form>
    </div>
  );
}

function ImportSnippetsDialog({ onClose, onSaved }: { onClose: () => void; onSaved: () => void }) {
  const t = useT();
  const [text, setText] = useState("");
  const [saved, setSaved] = useState<number | null>(null);
  const found = parseSnippets(text);

  const run = async () => {
    let count = 0;
    for (const pair of found) {
      try {
        await snippetSave(null, pair.trigger, pair.body);
        count += 1;
      } catch {
        // A trigger already taken or not allowed: the rest still go in.
      }
    }
    setSaved(count);
    onSaved();
  };

  return (
    <div className="scrim" role="dialog" aria-modal="true" aria-label={t("words.import")} onClick={(event) => event.target === event.currentTarget && onClose()}>
      <div className="dialog wide">
        <h2>{t("words.import")}</h2>
        <p className="muted">{t("snippets.importHint")}</p>
        <textarea className="field tall" rows={8} autoFocus value={text} placeholder={"manzilim → Toşkent, Navoiy köçasi 12\nimzo | Hurmat bilan, Samir"} onChange={(event) => setText(event.target.value)} />
        {saved !== null && <p className="good-note">{t("snippets.importDone", { count: saved })}</p>}
        <div className="dialog-actions">
          <button type="button" className="btn" onClick={onClose}>
            {t(saved === null ? "dialog.cancel" : "dialog.done")}
          </button>
          <button type="button" className="btn solid" disabled={found.length === 0 || saved !== null} onClick={() => void run()}>
            {t("snippets.importCount", { count: found.length })}
          </button>
        </div>
      </div>
    </div>
  );
}
