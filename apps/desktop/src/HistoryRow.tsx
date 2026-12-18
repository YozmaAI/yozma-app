import { Check, Copy, Flag, MoreVertical, Pause, Play } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { type Session, copyText, deleteSession, exportSessionAudio, restoreOriginal, retrySession, sendFeedback, sessionAudio } from "./api";
import { formatTimeOfDay, stateNote } from "./format";
import { useT } from "./i18n";

/** One sound at a time across the whole list: starting another stops the first. */
export function usePlayer(onProblem: (message: string) => void) {
  const t = useT();
  const audio = useRef<HTMLAudioElement | null>(null);
  const [playing, setPlaying] = useState<string | null>(null);

  const stop = () => {
    const current = audio.current;
    if (current) {
      current.pause();
      URL.revokeObjectURL(current.src);
    }
    audio.current = null;
    setPlaying(null);
  };

  useEffect(() => stop, []);

  const toggle = async (id: string) => {
    if (playing === id) return stop();
    stop();
    try {
      const url = URL.createObjectURL(new Blob([await sessionAudio(id)], { type: "audio/wav" }));
      const element = new Audio(url);
      element.onended = stop;
      audio.current = element;
      setPlaying(id);
      await element.play();
    } catch {
      stop();
      onProblem(t("history.actionFailed"));
    }
  };

  return { playing, toggle };
}

interface HistoryRowProps {
  session: Session;
  playing: boolean;
  onPlay: () => void;
  onChanged: () => void;
  onProblem: (message: string) => void;
  onNotice: (message: string) => void;
}

/** How long a row stays open after the pointer leaves it. */
const COLLAPSE_AFTER_MS = 1500;

/**
 * A long text shows its first lines and "…". A click opens it whole, and it closes again a moment
 * after the pointer leaves, so the list stays easy to scan. Copying always takes the whole text.
 */
function HistoryText({ text, note }: { text: string | null; note: string | null }) {
  const t = useT();
  const body = useRef<HTMLSpanElement>(null);
  const [expanded, setExpanded] = useState(false);
  const [long, setLong] = useState(false);
  const closing = useRef<ReturnType<typeof setTimeout> | null>(null);

  const stopClosing = () => {
    if (closing.current) clearTimeout(closing.current);
    closing.current = null;
  };

  useEffect(() => stopClosing, []);

  // Measured while shut: only a text that does not fit gets the "…" and the click.
  useLayoutEffect(() => {
    const element = body.current;
    if (!element || expanded) return;
    const measure = () => setLong(element.scrollHeight > element.clientHeight + 1);
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  }, [text, expanded]);

  const toggle = () => {
    // Selecting part of the text to copy it is not a click on the row.
    if (window.getSelection()?.toString()) return;
    stopClosing();
    setExpanded((open) => !open);
  };

  const interactive = long || expanded;
  return (
    <p
      className={text ? "history-text" : "history-text none"}
      onMouseEnter={stopClosing}
      onMouseLeave={() => {
        if (!expanded) return;
        stopClosing();
        closing.current = setTimeout(() => setExpanded(false), COLLAPSE_AFTER_MS);
      }}
    >
      <span
        ref={body}
        className={expanded ? "history-body" : "history-body shut"}
        role={interactive ? "button" : undefined}
        tabIndex={interactive ? 0 : undefined}
        aria-expanded={interactive ? expanded : undefined}
        title={interactive ? t(expanded ? "history.collapse" : "history.expand") : undefined}
        onClick={interactive ? toggle : undefined}
        onKeyDown={
          interactive
            ? (event) => {
                if (event.key !== "Enter" && event.key !== " ") return;
                event.preventDefault();
                toggle();
              }
            : undefined
        }
      >
        {text ?? t("dictation.noText")}
      </span>
      {note && <span className="history-note">{note}</span>}
    </p>
  );
}

/** A dictation in the history, with what can be done to it when the pointer rests on it. */
export function HistoryRow({ session, playing, onPlay, onChanged, onProblem, onNotice }: HistoryRowProps) {
  const t = useT();
  const [copied, setCopied] = useState(false);
  const [menu, setMenu] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const [retrying, setRetrying] = useState(false);
  const [reporting, setReporting] = useState(false);
  const menuRef = useRef<HTMLDivElement>(null);
  const note = retrying ? t("history.retrying") : stateNote(session.state, t);

  useEffect(() => {
    if (!menu) return;
    const away = (event: MouseEvent) => !menuRef.current?.contains(event.target as Node) && close();
    const escape = (event: KeyboardEvent) => event.key === "Escape" && close();
    document.addEventListener("mousedown", away);
    document.addEventListener("keydown", escape);
    return () => {
      document.removeEventListener("mousedown", away);
      document.removeEventListener("keydown", escape);
    };
  }, [menu]);

  const close = () => {
    setMenu(false);
    setConfirming(false);
  };

  const run = async (action: () => Promise<unknown>, failure = t("history.actionFailed")) => {
    close();
    try {
      await action();
      onChanged();
    } catch {
      onProblem(failure);
    }
  };

  const copy = async () => {
    if (!session.text) return;
    try {
      await copyText(session.text);
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    } catch {
      onProblem(t("problem.copy"));
    }
  };

  const retry = async () => {
    setRetrying(true);
    await run(() => retrySession(session.id), t("history.retryFailed"));
    setRetrying(false);
  };

  const extract = () =>
    run(async () => {
      const when = new Date(session.startedAtMs);
      const pad = (value: number) => String(value).padStart(2, "0");
      const name = `Yozma ${when.getFullYear()}-${pad(when.getMonth() + 1)}-${pad(when.getDate())} ${pad(when.getHours())}.${pad(when.getMinutes())}`;
      onNotice(t("history.saved", { path: await exportSessionAudio(session.id, name) }));
    });

  return (
    <li className={menu ? "open" : undefined}>
      <span className="history-time">{formatTimeOfDay(session.startedAtMs)}</span>
      <HistoryText text={session.text} note={note || null} />
      <div className="history-actions">
        {session.hasAudio && (
          <button type="button" className="icon-btn" aria-label={t(playing ? "history.pause" : "history.play")} title={t(playing ? "history.pause" : "history.play")} onClick={onPlay}>
            {playing ? <Pause size={14} strokeWidth={1.6} /> : <Play size={14} strokeWidth={1.6} />}
          </button>
        )}
        {session.text && (
          <button type="button" className="icon-btn" aria-label={t("dictation.copy")} title={copied ? t("dictation.copied") : t("dictation.copy")} onClick={() => void copy()}>
            {copied ? <Check size={14} strokeWidth={1.6} /> : <Copy size={14} strokeWidth={1.6} />}
          </button>
        )}
        <button type="button" className="icon-btn" aria-label={t("history.flag")} title={t("history.flag")} onClick={() => setReporting(true)}>
          <Flag size={14} strokeWidth={1.6} />
        </button>
        <div className="row-menu-anchor" ref={menuRef}>
          <button type="button" className="icon-btn" aria-label={t("history.more")} title={t("history.more")} aria-haspopup="menu" aria-expanded={menu} onClick={() => (menu ? close() : setMenu(true))}>
            <MoreVertical size={14} strokeWidth={1.6} />
          </button>
          {menu && (
            <div className="row-menu" role="menu">
              {session.original && (
                <button type="button" role="menuitem" onClick={() => void run(() => restoreOriginal(session.id))}>
                  {t("history.undoEdit")}
                </button>
              )}
              {session.hasAudio && (
                <button type="button" role="menuitem" disabled={retrying} onClick={() => void retry()}>
                  {t("history.retry")}
                </button>
              )}
              {session.hasAudio && (
                <button type="button" role="menuitem" onClick={() => void extract()}>
                  {t("history.extract")}
                </button>
              )}
              <button
                type="button"
                role="menuitem"
                className="danger"
                onClick={() => (confirming ? void run(() => deleteSession(session.id)) : setConfirming(true))}
              >
                {t(confirming ? "history.deleteConfirm" : "history.delete")}
              </button>
            </div>
          )}
        </div>
      </div>
      {/* On the body: a row can sit inside a moving element, and a fixed layer there would move with it. */}
      {reporting && createPortal(<FeedbackDialog transcript={session.text ?? ""} onClose={() => setReporting(false)} />, document.body)}
    </li>
  );
}

/** What someone expected instead. Only the text and the app version go; never the audio. */
function FeedbackDialog({ transcript, onClose }: { transcript: string; onClose: () => void }) {
  const t = useT();
  const [expected, setExpected] = useState("");
  const [state, setState] = useState<"writing" | "sending" | "sent" | "failed">("writing");

  const send = async () => {
    setState("sending");
    try {
      await sendFeedback(transcript, expected.trim());
      setState("sent");
      setTimeout(onClose, 1200);
    } catch {
      setState("failed");
    }
  };

  return (
    <div className="scrim" role="dialog" aria-modal="true" aria-label={t("feedback.title")} onClick={(event) => event.target === event.currentTarget && onClose()}>
      <div className="dialog feedback-dialog">
        <h2>{t("feedback.title")}</h2>
        <p className="muted">{t("feedback.body")}</p>
        {transcript && <p className="feedback-quote">{transcript}</p>}
        <textarea
          className="field"
          rows={4}
          maxLength={2000}
          autoFocus
          placeholder={t("feedback.placeholder")}
          aria-label={t("feedback.placeholder")}
          value={expected}
          onChange={(event) => setExpected(event.target.value)}
          disabled={state === "sending" || state === "sent"}
        />
        {state === "sent" && <p className="good-note">{t("feedback.sent")}</p>}
        {state === "failed" && <p className="inline-problem">{t("feedback.failed")}</p>}
        <div className="dialog-actions">
          <button type="button" className="btn" onClick={onClose}>
            {t("feedback.cancel")}
          </button>
          <button type="button" className="btn solid" disabled={!expected.trim() || state === "sending" || state === "sent"} onClick={() => void send()}>
            {t("feedback.send")}
          </button>
        </div>
      </div>
    </div>
  );
}
