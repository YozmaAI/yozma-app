import { ArrowUp, ImagePlus, X } from "lucide-react";
import { useCallback, useContext, useEffect, useRef, useState } from "react";
import { HELP_CHANGED, type HelpMessage, type HelpProblem, helpDetails, helpMessages, helpPicture, helpSeen, helpWrite } from "./api";
import { useAppEvent } from "./app-event";
import { dayKey, formatDay, formatTimeOfDay } from "./format";
import { LONGEST_MESSAGE, readPicture, startsDay } from "./help";
import { LocaleContext, type MessageKey, useT } from "./i18n";

/** While the window is open an answer should not need another look at the clock. */
const LOOK_EVERY_MS = 20_000;

const PROBLEMS: Record<HelpProblem, MessageKey> = {
  offline: "help.offline",
  too_many: "help.tooMany",
  too_large: "help.tooLarge",
  signed_out: "help.signedOut",
  failed: "help.failed",
};
const problemOf = (error: unknown): MessageKey => PROBLEMS[error as HelpProblem] ?? "help.failed";

function Picture({ id, onSize }: { id: string; onSize: () => void }) {
  const t = useT();
  const [address, setAddress] = useState<string | null>(null);
  const [large, setLarge] = useState(false);
  useEffect(() => {
    let gone = false;
    void helpPicture(id).then((picture) => !gone && setAddress(picture), () => {});
    return () => {
      gone = true;
    };
  }, [id]);
  if (!address) return <span className="help-picture waiting" />;
  return (
    <button type="button" className={large ? "help-picture large" : "help-picture"} aria-label={t("help.picture")} onClick={() => setLarge(!large)}>
      <img src={address} alt="" onLoad={onSize} />
    </button>
  );
}

/** One conversation with the people behind Yozma: what does not work, a question, an idea. */
export function HelpDialog({ onClose }: { onClose: () => void }) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const [messages, setMessages] = useState<HelpMessage[] | null>(null);
  const [text, setText] = useState("");
  const [picture, setPicture] = useState<{ kind: string; base64: string; address: string } | null>(null);
  const [withDetails, setWithDetails] = useState(true);
  const [details, setDetails] = useState<string | null>(null);
  const [sending, setSending] = useState(false);
  const [problem, setProblem] = useState<MessageKey | null>(null);
  const end = useRef<HTMLDivElement>(null);
  const files = useRef<HTMLInputElement>(null);

  const look = useCallback(
    () =>
      helpMessages().then(
        (now) => {
          setMessages((before) => (before && before.length === now.length ? before : now));
          if (now.some((one) => one.from === "owner")) void helpSeen().catch(() => {});
        },
        (error) => {
          setMessages((before) => before ?? []);
          setProblem(problemOf(error));
        },
      ),
    [],
  );
  useEffect(() => {
    void look();
    const timer = setInterval(() => void look(), LOOK_EVERY_MS);
    return () => clearInterval(timer);
  }, [look]);
  useAppEvent(HELP_CHANGED, () => void look());
  const toTheEnd = useCallback(() => {
    end.current?.scrollIntoView({ block: "end" });
  }, []);
  useEffect(toTheEnd, [toTheEnd, messages]);

  const take = async (file: Blob | null | undefined) => {
    if (!file) return;
    const read = await readPicture(file);
    setPicture(read);
    setProblem(read ? null : "help.noPicture");
  };

  const send = async () => {
    if (sending || !text.trim()) return;
    setSending(true);
    setProblem(null);
    try {
      await helpWrite(text.trim(), withDetails, picture && { kind: picture.kind, base64: picture.base64 });
      setText("");
      setPicture(null);
      await look();
    } catch (error) {
      setProblem(problemOf(error));
    } finally {
      setSending(false);
    }
  };

  const written = messages !== null && messages.length > 0;

  return (
    <div className="scrim" role="dialog" aria-modal="true" aria-label={t("help.title")} onClick={(event) => event.target === event.currentTarget && onClose()}>
      <div
        className="dialog wide help-dialog"
        onDragOver={(event) => event.preventDefault()}
        onDrop={(event) => {
          event.preventDefault();
          void take(event.dataTransfer.files[0]);
        }}
      >
        <button type="button" className="icon-btn dialog-close" aria-label={t("window.close")} onClick={onClose}>
          <X size={15} strokeWidth={1.6} />
        </button>
        <h2>{t("help.title")}</h2>
        <p className="muted">{t("help.body")}</p>

        {written && (
          <div className="help-talk" aria-live="polite">
            {messages.map((one, index) => (
              <div key={one.id} className="help-turn">
                {startsDay(messages, index) && <p className="help-day">{formatDay(dayKey(one.at, new Date()), locale, t)}</p>}
                <div className={one.from === "person" ? "help-said mine" : "help-said"}>
                  {one.from === "owner" && <b>Yozma</b>}
                  {one.picture && <Picture id={one.id} onSize={toTheEnd} />}
                  <p>{one.text}</p>
                  <time>{formatTimeOfDay(one.at)}</time>
                </div>
              </div>
            ))}
            <div ref={end} />
          </div>
        )}

        <div className="help-write">
          <textarea
            // Whoever opens this came to write.
            autoFocus
            className={written ? undefined : "first"}
            maxLength={LONGEST_MESSAGE}
            value={text}
            placeholder={t(written ? "help.more" : "help.placeholder")}
            aria-label={t("help.placeholder")}
            onChange={(event) => setText(event.target.value)}
            onPaste={(event) => {
              const pasted = [...event.clipboardData.items].find((item) => item.type.startsWith("image/"));
              if (!pasted) return;
              event.preventDefault();
              void take(pasted.getAsFile());
            }}
            onKeyDown={(event) => {
              if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) void send();
            }}
          />
          {picture && (
            <div className="help-attached">
              <img src={picture.address} alt="" />
              <button type="button" className="icon-btn" aria-label={t("help.removePicture")} onClick={() => setPicture(null)}>
                <X size={13} strokeWidth={1.8} />
              </button>
            </div>
          )}
          <div className="help-tools">
            <button type="button" className="btn soft" onClick={() => files.current?.click()}>
              <ImagePlus size={15} strokeWidth={1.6} />
              {t("help.addPicture")}
            </button>
            <input ref={files} type="file" accept="image/*" hidden onChange={(event) => (void take(event.target.files?.[0]), (event.target.value = ""))} />
            <button type="button" className="btn solid" data-action="send" disabled={sending || !text.trim()} onClick={() => void send()}>
              {t(sending ? "help.sending" : "help.send")}
              <ArrowUp size={14} strokeWidth={2} />
            </button>
          </div>
        </div>

        {problem && (
          <p className="inline-problem" role="alert">
            {t(problem)}
          </p>
        )}

        <div className="help-details">
          <label>
            <input type="checkbox" checked={withDetails} onChange={(event) => setWithDetails(event.target.checked)} />
            {t("help.details")}
          </label>
          <button type="button" className="btn link" aria-expanded={details !== null} onClick={() => (details === null ? void helpDetails().then(setDetails, () => {}) : setDetails(null))}>
            {t(details === null ? "help.show" : "help.hide")}
          </button>
        </div>
        {details !== null && <pre className="help-raw">{details}</pre>}
      </div>
    </div>
  );
}
