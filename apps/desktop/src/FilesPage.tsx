import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { Check, Copy, Download, FileAudio, Search, Trash2 } from "lucide-react";
import { useCallback, useContext, useEffect, useMemo, useRef, useState } from "react";
import { PageHead } from "./PageHead";
import {
  type Account,
  FILE_EXTENSIONS,
  FILE_PROGRESS,
  type FileDone,
  type FileFail,
  type FileHistoryItem,
  type FileProgress,
  account,
  clearFileHistory,
  copyText,
  deleteFileHistoryItem,
  fileCancel,
  fileHistory,
  fileTranscribeBytes,
  fileTranscribePath,
  saveTextFile,
  settings,
} from "./api";
import { type IncomingFile, asFail, clock, extensionOf, failMessage, fileMatches, fileTitle, minutes, textFileName } from "./files";
import { type DayKey, dayKey, formatDay, formatTimeOfDay } from "./format";
import { LocaleContext, useT } from "./i18n";

const ACCEPT = FILE_EXTENSIONS.map((extension) => `.${extension}`).join(",");

type Stage = { kind: "idle" } | { kind: "busy"; progress: FileProgress | null } | { kind: "done"; text: string } | { kind: "failed"; fail: FileFail };

/**
 * Files and voice messages to text, Plus and Pro. A file dropped on the window comes by its path;
 * one picked here is read here and its bytes go over. Either way the computer cuts it into parts
 * of at most five minutes and sends them in turn. The audio is not kept.
 *
 * `incoming` is a file that came from outside this page: opened with Yozma ("Open with", a double
 * click on a voice message saved from Telegram Desktop) or dropped on another page. It goes to
 * text at once, with no button to press.
 *
 * What came back is kept, sealed, in the page's own history under the drop zone, for as long as
 * the privacy setting keeps the dictation history. It stays on this computer.
 */
export function FilesPage({ onPlans, incoming = null }: { onPlans: () => void; incoming?: IncomingFile | null }) {
  const t = useT();
  const [plan, setPlan] = useState<Account | null>(null);
  const [stage, setStage] = useState<Stage>({ kind: "idle" });
  const [over, setOver] = useState(false);
  const [copied, setCopied] = useState(false);
  const picker = useRef<HTMLInputElement>(null);
  const busy = stage.kind === "busy";
  const busyRef = useRef(false);
  busyRef.current = busy;

  const readPlan = useCallback(() => void account().then(setPlan, () => setPlan(null)), []);
  useEffect(readPlan, [readPlan]);

  // The files turned into text before, and whether the privacy setting keeps any.
  const [items, setItems] = useState<FileHistoryItem[]>([]);
  const [keepsNone, setKeepsNone] = useState(false);
  const readHistory = useCallback(() => {
    void fileHistory().then(setItems, () => undefined);
    void settings().then((current) => setKeepsNone(current.retention === "never"), () => undefined);
  }, []);
  useEffect(readHistory, [readHistory]);
  const [viewing, setViewing] = useState<FileHistoryItem | null>(null);
  const [actionProblem, setActionProblem] = useState(false);

  const locked = plan?.files === false;

  const run = useCallback(
    async (start: () => Promise<FileDone>) => {
      if (busyRef.current) return;
      setCopied(false);
      setViewing(null);
      setStage({ kind: "busy", progress: null });
      try {
        const done = await start();
        setStage({ kind: "done", text: done.text });
        if (done.secondsLeft !== null) setPlan((old) => (old ? { ...old, fileSecondsLeft: done.secondsLeft } : old));
      } catch (error) {
        setStage({ kind: "failed", fail: asFail(error) });
        readPlan();
      }
      readHistory();
    },
    [readPlan, readHistory],
  );

  // How far the computer got, as it tells.
  useEffect(() => {
    let stop: (() => void) | undefined;
    let gone = false;
    listen<FileProgress>(FILE_PROGRESS, (event) =>
      setStage((old) => (old.kind === "busy" ? { kind: "busy", progress: event.payload } : old)),
    )
      .then((unlisten) => (gone ? unlisten() : (stop = unlisten)))
      .catch(() => {});
    return () => {
      gone = true;
      stop?.();
    };
  }, []);

  // A file dropped anywhere on the window. The window hands over paths, not the files themselves.
  useEffect(() => {
    if (locked) return;
    let stop: (() => void) | undefined;
    let gone = false;
    try {
      getCurrentWebview()
        .onDragDropEvent((event) => {
          if (event.payload.type === "over" || event.payload.type === "enter") setOver(true);
          else if (event.payload.type === "leave") setOver(false);
          else if (event.payload.type === "drop") {
            setOver(false);
            const path = event.payload.paths[0];
            if (path) void run(() => fileTranscribePath(path));
          }
        })
        .then((unlisten) => (gone ? unlisten() : (stop = unlisten)))
        .catch(() => {});
    } catch {
      // Looking at the Hub in a browser: there is no window to listen to.
    }
    return () => {
      gone = true;
      stop?.();
    };
  }, [locked, run]);

  // Each file handed over once. A free plan sees the note about plans instead: the computer asks
  // the plan before it reads anything, so a file sent before the plan is known ends the same way.
  const handled = useRef(0);
  useEffect(() => {
    if (!incoming || incoming.id === handled.current || locked) return;
    handled.current = incoming.id;
    setSaved(null);
    void run(() => fileTranscribePath(incoming.path));
  }, [incoming, locked, run]);

  const pick = async (file: File | undefined) => {
    if (!file) return;
    const bytes = new Uint8Array(await file.arrayBuffer());
    void run(() => fileTranscribeBytes(bytes, extensionOf(file.name), file.name));
  };

  const copy = async (text: string) => {
    try {
      await copyText(text);
      setCopied(true);
    } catch {
      setCopied(false);
    }
  };

  // A plain text file in Downloads. The app saves it itself: a browser-style download link does
  // nothing inside the app window, which is why this button used to stay silent.
  const [saved, setSaved] = useState<{ ok: boolean; path?: string } | null>(null);
  const save = async (text: string, name = `Yozma ${new Date().toISOString().slice(0, 10)}`) => {
    try {
      const path = await saveTextFile(text, name);
      setSaved({ ok: true, path });
    } catch {
      setSaved({ ok: false });
    }
  };

  const left = plan?.fileSecondsLeft;
  const failed = stage.kind === "failed" ? stage.fail : null;
  const message = failed ? failMessage(failed, t) : null;
  const text = stage.kind === "done" ? stage.text : (failed?.text ?? "");

  const open = (item: FileHistoryItem) => {
    setActionProblem(false);
    setCopied(false);
    setSaved(null);
    setStage({ kind: "idle" });
    setViewing(item);
  };
  const remove = async (id: number) => {
    try {
      await deleteFileHistoryItem(id);
      if (viewing?.id === id) setViewing(null);
    } catch {
      setActionProblem(true);
    }
    readHistory();
  };

  return (
    <div className="page-inner narrow">
      <PageHead title={t("nav.files")}>{left != null && !locked && <span className="muted">{t("files.left", { minutes: minutes(left) })}</span>}</PageHead>
      <div className="page-rule" />
      {locked ? (
        <section className="promo" role="status">
          <p>{t("files.locked")}</p>
          <button type="button" className="btn soft" onClick={onPlans}>
            {t("usage.plans")}
          </button>
        </section>
      ) : (
        <>
          {actionProblem && (
            <p className="problem" role="alert">
              {t("history.actionFailed")}
            </p>
          )}
          {message && (
            <p className="problem" role="alert">
              {message}
              {(failed?.code === "plan" || failed?.code === "quota" || failed?.code === "too_long") && (
                <button type="button" className="btn soft inline-btn" onClick={onPlans}>
                  {t("usage.plans")}
                </button>
              )}
            </p>
          )}
          {!busy && stage.kind !== "done" && viewing === null && (
            <section className={over ? "file-drop over" : "file-drop"}>
              <FileAudio size={28} strokeWidth={1.4} aria-hidden />
              <p className="file-drop-title">{t("files.drop")}</p>
              <p className="muted">{t("files.kinds")}</p>
              <button type="button" className="btn solid" onClick={() => picker.current?.click()}>
                {t("files.pick")}
              </button>
              <input
                ref={picker}
                type="file"
                accept={ACCEPT}
                hidden
                onChange={(event) => {
                  void pick(event.target.files?.[0]);
                  event.target.value = "";
                }}
              />
            </section>
          )}
          {busy && (
            <section className="file-drop" role="status" aria-live="polite">
              <p className="file-drop-title">
                {stage.progress?.stage === "sending"
                  ? t("files.sending", { part: stage.progress.part, parts: stage.progress.parts })
                  : t("files.reading", { time: clock(stage.progress?.seconds ?? 0) })}
              </p>
              {stage.progress?.stage === "sending" && (
                <progress max={stage.progress.parts} value={stage.progress.part - 1} aria-hidden />
              )}
              <button type="button" className="btn" onClick={() => void fileCancel()}>
                {t("files.cancel")}
              </button>
            </section>
          )}
          {viewing !== null && !busy && (
            <section className="note-compose">
              <p className="file-name">{fileTitle(viewing.name, t)}</p>
              <textarea
                className="note-field"
                rows={Math.min(18, Math.max(6, Math.ceil(viewing.text.length / 80)))}
                readOnly
                value={viewing.text}
                aria-label={fileTitle(viewing.name, t)}
              />
              {saved && (
                <p className={saved.ok ? "muted" : "inline-problem"} role="status">
                  {saved.ok ? t("history.saved", { path: saved.path ?? "" }) : t("files.saveProblem")}
                </p>
              )}
              <div className="note-compose-foot">
                <button type="button" className="btn" onClick={() => { setSaved(null); setViewing(null); }}>
                  {t("files.close")}
                </button>
                <div className="row-actions">
                  <button type="button" className="btn" onClick={() => void remove(viewing.id)}>
                    {t("history.delete")}
                  </button>
                  <button type="button" className="btn" onClick={() => void save(viewing.text, textFileName(viewing))}>
                    {t("files.save")}
                  </button>
                  <button type="button" className="btn solid" onClick={() => void copy(viewing.text)}>
                    {t(copied ? "files.copied" : "files.copy")}
                  </button>
                </div>
              </div>
            </section>
          )}
          {text !== "" && (
            <section className="note-compose">
              {failed && <p className="muted">{t("files.partial")}</p>}
              <textarea className="note-field" rows={Math.min(18, Math.max(6, Math.ceil(text.length / 80)))} readOnly value={text} aria-label={t("nav.files")} />
              {saved && (
                <p className={saved.ok ? "muted" : "inline-problem"} role="status">
                  {saved.ok ? t("history.saved", { path: saved.path ?? "" }) : t("files.saveProblem")}
                </p>
              )}
              <div className="note-compose-foot">
                <button type="button" className="btn" onClick={() => { setSaved(null); setStage({ kind: "idle" }); }}>
                  {t("files.another")}
                </button>
                <div className="row-actions">
                  <button type="button" className="btn" onClick={() => void save(text)}>
                    {t("files.save")}
                  </button>
                  <button type="button" className="btn solid" onClick={() => void copy(text)}>
                    {t(copied ? "files.copied" : "files.copy")}
                  </button>
                </div>
              </div>
            </section>
          )}
          <FileHistory items={items} keepsNone={keepsNone} onOpen={open} onRemove={(id) => void remove(id)} onCleared={readHistory} />
        </>
      )}
    </div>
  );
}

function groupByDay(items: FileHistoryItem[], now: Date): { day: DayKey; rows: FileHistoryItem[] }[] {
  const groups: { day: DayKey; rows: FileHistoryItem[] }[] = [];
  for (const item of items) {
    const day = dayKey(item.createdAt, now);
    const last = groups[groups.length - 1];
    if (last && last.day.id === day.id) last.rows.push(item);
    else groups.push({ day, rows: [item] });
  }
  return groups;
}

/** The files turned into text before, newest first, by day, as the dictation history shows them. */
function FileHistory({
  items,
  keepsNone,
  onOpen,
  onRemove,
  onCleared,
}: {
  items: FileHistoryItem[];
  keepsNone: boolean;
  onOpen: (item: FileHistoryItem) => void;
  onRemove: (id: number) => void;
  onCleared: () => void;
}) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const [searching, setSearching] = useState(false);
  const [query, setQuery] = useState("");
  const [clearing, setClearing] = useState(false);
  const [problem, setProblem] = useState(false);
  const shown = useMemo(() => items.filter((item) => fileMatches(item, query)), [items, query]);
  const groups = useMemo(() => groupByDay(shown, new Date()), [shown]);

  const clear = async () => {
    setClearing(false);
    try {
      await clearFileHistory();
      setProblem(false);
    } catch {
      setProblem(true);
    }
    onCleared();
  };

  return (
    <section className="history-section" aria-label={t("files.history")}>
      <div className="history-head">
        <span className="overline">{t("files.history")}</span>
        <div className="row-actions">
          {searching ? (
            <input
              type="text"
              className="history-search"
              placeholder={t("files.search")}
              aria-label={t("files.search")}
              autoFocus
              value={query}
              onChange={(event) => setQuery(event.target.value)}
              onBlur={() => query === "" && setSearching(false)}
            />
          ) : (
            items.length > 0 && (
              <button type="button" className="icon-btn" aria-label={t("files.search")} title={t("files.search")} onClick={() => setSearching(true)}>
                <Search size={14} strokeWidth={1.6} />
              </button>
            )
          )}
          {items.length > 0 &&
            (clearing ? (
              <>
                <span className="muted">{t("files.clearConfirm")}</span>
                <button type="button" className="btn soft" onClick={() => void clear()}>
                  {t("dictation.clear")}
                </button>
                <button type="button" className="btn" onClick={() => setClearing(false)}>
                  {t("feedback.cancel")}
                </button>
              </>
            ) : (
              <button type="button" className="btn" onClick={() => setClearing(true)}>
                {t("dictation.clear")}
              </button>
            ))}
        </div>
      </div>
      {problem && (
        <p className="inline-problem" role="alert">
          {t("history.actionFailed")}
        </p>
      )}
      {items.length === 0 && <p className="empty">{t(keepsNone ? "files.historyOff" : "files.historyEmpty")}</p>}
      {items.length > 0 && groups.length === 0 && <p className="empty">{t("history.noMatch")}</p>}
      {groups.map((group) => (
        <div className="history-day" key={group.day.id}>
          <span className="overline">{formatDay(group.day, locale, t)}</span>
          <ul>
            {group.rows.map((item) => (
              <FileHistoryRow key={item.id} item={item} onOpen={() => onOpen(item)} onRemove={() => onRemove(item.id)} />
            ))}
          </ul>
        </div>
      ))}
    </section>
  );
}

function FileHistoryRow({ item, onOpen, onRemove }: { item: FileHistoryItem; onOpen: () => void; onRemove: () => void }) {
  const t = useT();
  const [copied, setCopied] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const [saved, setSaved] = useState<string | null>(null);

  const copy = async () => {
    try {
      await copyText(item.text);
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    } catch {
      setCopied(false);
    }
  };

  const save = async () => {
    try {
      setSaved(t("history.saved", { path: await saveTextFile(item.text, textFileName(item)) }));
    } catch {
      setSaved(t("files.saveProblem"));
    }
  };

  return (
    <li className={confirming ? "open" : undefined}>
      <span className="history-time">{formatTimeOfDay(item.createdAt)}</span>
      <p className="history-text">
        <span className="file-name">{fileTitle(item.name, t)}</span>
        <span
          className="history-body shut"
          role="button"
          tabIndex={0}
          title={t("history.expand")}
          onClick={() => !window.getSelection()?.toString() && onOpen()}
          onKeyDown={(event) => {
            if (event.key !== "Enter" && event.key !== " ") return;
            event.preventDefault();
            onOpen();
          }}
        >
          {item.text}
        </span>
        <span className="history-note">{saved ?? clock(item.seconds)}</span>
      </p>
      <div className="history-actions">
        <button type="button" className="icon-btn" aria-label={t("files.copy")} title={t(copied ? "files.copied" : "files.copy")} onClick={() => void copy()}>
          {copied ? <Check size={14} strokeWidth={1.6} /> : <Copy size={14} strokeWidth={1.6} />}
        </button>
        <button type="button" className="icon-btn" aria-label={t("files.save")} title={t("files.save")} onClick={() => void save()}>
          <Download size={14} strokeWidth={1.6} />
        </button>
        {confirming ? (
          <button type="button" className="btn soft" autoFocus onClick={onRemove} onBlur={() => setConfirming(false)}>
            {t("history.deleteConfirm")}
          </button>
        ) : (
          <button type="button" className="icon-btn" aria-label={t("history.delete")} title={t("history.delete")} onClick={() => setConfirming(true)}>
            <Trash2 size={14} strokeWidth={1.6} />
          </button>
        )}
      </div>
    </li>
  );
}
