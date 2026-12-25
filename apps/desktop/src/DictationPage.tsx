import { Bot, FileText, Mail, MessageSquare, NotebookPen, Search, Send, Sparkles } from "lucide-react";
import { useCallback, useContext, useEffect, useMemo, useState } from "react";
import { SignInButtons, useAuthState } from "./AccountPanel";
import { Art } from "./Art";
import { withKeycap } from "./Keycap";
import { type Session, type Settings, type Stats, openTryPlace, recentSessions, stats } from "./api";
import { HistoryRow, usePlayer } from "./HistoryRow";
import { type DayKey, dayKey, formatDay, formatNumber, localDay, streakDays, wordsPerMinute } from "./format";
import { LocaleContext, type MessageKey, useT } from "./i18n";
import { shortcutLabel } from "./shortcut";
import { LaterCard } from "./LaterCard";
import { AccessNotice, useSystemAccess } from "./SystemAccess";
import { voiceProgress } from "./voice";

const REFRESH_MS = 3000;

function groupByDay(sessions: Session[], now: Date): { day: DayKey; rows: Session[] }[] {
  const groups: { day: DayKey; rows: Session[] }[] = [];
  for (const session of sessions) {
    const day = dayKey(session.startedAtMs, now);
    const last = groups[groups.length - 1];
    if (last && last.day.id === day.id) last.rows.push(session);
    else groups.push({ day, rows: [session] });
  }
  return groups;
}

interface DictationPageProps {
  current: Settings;
  onSettings: () => void;
  onFirstUse: () => void;
  onOpenVoice: () => void;
  /** Kotib was opened to this account and has not been looked at yet. */
  kotibNew: boolean;
  onKotib: () => void;
}

export function DictationPage({ current, onSettings, onFirstUse, onOpenVoice, kotibNew, onKotib }: DictationPageProps) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const [sessions, setSessions] = useState<Session[]>([]);
  const [totals, setTotals] = useState<Stats | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const player = usePlayer(setProblem);
  const [searching, setSearching] = useState(false);
  const [query, setQuery] = useState("");
  // The bar's "sign in" button leads here, so the way in has to be on this page.
  const { state: auth } = useAuthState(setProblem, t);

  const refresh = useCallback(async () => {
    try {
      const now = new Date();
      const [nextSessions, nextTotals] = await Promise.all([recentSessions(), stats(now.getTimezoneOffset())]);
      setSessions(nextSessions);
      setTotals(nextTotals);
      setProblem(null);
    } catch {
      setProblem(t("problem.history"));
    }
  }, [t]);

  useEffect(() => {
    void refresh();
    const timer = setInterval(() => void refresh(), REFRESH_MS);
    return () => clearInterval(timer);
  }, [refresh]);

  const shown = useMemo(() => {
    const wanted = query.trim().toLocaleLowerCase();
    return wanted ? sessions.filter((session) => session.text?.toLocaleLowerCase().includes(wanted)) : sessions;
  }, [sessions, query]);
  const groups = useMemo(() => groupByDay(shown, new Date()), [shown]);

  const words = totals?.words ?? 0;
  const rate = totals ? wordsPerMinute(totals.words, totals.speakingMs) : null;
  const streak = totals ? streakDays(totals.days, localDay(new Date())) : 0;
  const needsSignIn = auth?.available && !auth.signedIn;

  return (
    <div className="page-inner">
      <h1 className="greeting">{withKeycap(t("home.greeting"), "amber", shortcutLabel(current.hotkey))}</h1>

      <AccessNotice />

      {problem && (
        <p className="problem" role="alert">
          {problem}
        </p>
      )}
      {notice && (
        <p className="good-note page-notice" role="status">
          {notice}
        </p>
      )}

      <div className="home-grid">
        <div className="home-main">
          {needsSignIn ? (
            <section className="banner" aria-label={t("account.signInTitle")}>
              <Art name="banner-home.webp" />
              <h2>{t("account.signInTitle")}</h2>
              <p>{t("account.noPassword")}</p>
              <SignInButtons loginProblem={auth.loginProblem} className="banner-signin" />
            </section>
          ) : (
            <section className="banner">
              <Art name="banner-home.webp" />
              <h2>{t("home.bannerTitle")}</h2>
              <p>{t("home.bannerBody")}</p>
              <button type="button" className="btn pulse" onClick={onFirstUse}>
                {t("home.bannerAction")}
              </button>
            </section>
          )}
          <LaterCard sessions={sessions} current={current} kotibNew={kotibNew} onKotib={onKotib} onSettings={onSettings} />
          <section className="history-section" aria-label={t("dictation.history")}>
            <div className="history-head">
              <span className="overline">{groups[0]?.day ? formatDay(groups[0].day, locale, t) : t("dictation.history")}</span>
              {searching ? (
                <input
                  type="text"
                  className="history-search"
                  placeholder={t("history.search")}
                  aria-label={t("history.search")}
                  autoFocus
                  value={query}
                  onChange={(event) => setQuery(event.target.value)}
                  onBlur={() => query === "" && setSearching(false)}
                />
              ) : (
                sessions.length > 0 && (
                  <button type="button" className="icon-btn" aria-label={t("history.search")} onClick={() => setSearching(true)}>
                    <Search size={14} strokeWidth={1.6} />
                  </button>
                )
              )}
            </div>
            {sessions.length === 0 && <p className="empty">{t("dictation.empty")}</p>}
            {sessions.length > 0 && groups.length === 0 && <p className="empty">{t("history.noMatch")}</p>}
            {groups.map((group, index) => (
              <div className="history-day" key={group.day.id}>
                {index > 0 && <span className="overline">{formatDay(group.day, locale, t)}</span>}
                <ul>
                  {group.rows.map((session) => (
                    <HistoryRow
                      key={session.id}
                      session={session}
                      playing={player.playing === session.id}
                      onPlay={() => void player.toggle(session.id)}
                      onChanged={() => void refresh()}
                      onProblem={setProblem}
                      onNotice={setNotice}
                    />
                  ))}
                </ul>
              </div>
            ))}
          </section>
        </div>
        <aside className="stats" aria-label={t("home.statsLabel")}>
          <div className="stat-list">
            <div className="stat">
              <strong>{formatNumber(words)}</strong>
              <span>{t("home.words")}</span>
            </div>
            <div className="stat">
              <strong>{rate ?? "—"}</strong>
              <span>{t("home.wpm")}</span>
            </div>
            <div className="stat">
              <strong>{streak}</strong>
              <span>{t("home.streak")}</span>
            </div>
          </div>
          {totals && <VoiceCard words={words} needed={totals.voiceProfileWords} onOpen={onOpenVoice} />}
        </aside>
      </div>

    </div>
  );
}

/** How far the voice profile is, under the numbers; once open, the way to it. */
function VoiceCard({ words, needed, onOpen }: { words: number; needed: number; onOpen: () => void }) {
  const t = useT();
  const progress = voiceProgress(words, needed);
  return (
    <button type="button" className="voice-card" onClick={onOpen}>
      <span className="voice-card-head">
        <Sparkles size={13} strokeWidth={1.6} />
        {t("home.voiceTitle")}
      </span>
      {progress.ready ? (
        <span className="voice-card-note ready">{t("home.voiceReady")}</span>
      ) : (
        <>
          <span className="meter" aria-hidden="true">
            <span style={{ width: `${progress.share * 100}%` }} />
          </span>
          <span className="voice-card-note">{t("home.voiceLeft", { words: formatNumber(progress.left) })}</span>
        </>
      )}
    </button>
  );
}

type FirstUse = "message" | "document" | "ai" | "note" | "email" | "post";

/**
 * `opens` is a place Yozma can open for the person to try in; `note` stays inside Yozma, on its
 * own notes page. The rest are apps only the person knows they use, so the steps name them.
 */
const FIRST_USES: { id: FirstUse; label: MessageKey; where: MessageKey; picture: string; Icon: typeof MessageSquare; opens?: boolean }[] = [
  { id: "message", label: "first.message", where: "first.whereMessage", picture: "demo-message.jpg", Icon: MessageSquare },
  { id: "document", label: "first.document", where: "first.whereDocument", picture: "demo-document.jpg", Icon: FileText, opens: true },
  { id: "ai", label: "first.ai", where: "first.whereAi", picture: "demo-ai.jpg", Icon: Bot, opens: true },
  { id: "note", label: "first.note", where: "first.whereNote", picture: "demo-note.jpg", Icon: NotebookPen },
  { id: "email", label: "first.email", where: "first.whereEmail", picture: "demo-email.jpg", Icon: Mail, opens: true },
  { id: "post", label: "first.post", where: "first.wherePost", picture: "demo-post.jpg", Icon: Send },
];

/**
 * After setup: pick something to try, then see how. Yozma stays open the whole time: the person
 * who has just finished setting up should never be left looking at an empty desktop.
 */
export function FirstUseSheet({ hotkey, onClose, onOpenNotes }: { hotkey: string; onClose: () => void; onOpenNotes: () => void }) {
  const t = useT();
  const [chosen, setChosen] = useState(FIRST_USES[0]!);
  const [steps, setSteps] = useState(false);
  const typing = useSystemAccess()?.typing ?? "all";
  const tryNow = () => {
    if (chosen.id === "note") return onOpenNotes();
    if (chosen.opens) void openTryPlace(chosen.id).catch(() => undefined);
    setSteps(true);
  };
  return (
    <div className="scrim" role="dialog" aria-modal="true" aria-label={t("first.title")} onClick={(event) => event.target === event.currentTarget && onClose()}>
      <div className="sheet first-use">
        {steps ? (
          <div className="first-left">
            <h1>{t("first.stepsTitle")}</h1>
            <ol className="first-steps">
              <li>{t(chosen.where)}</li>
              <li>{t("first.stepClick")}</li>
              <li>{withKeycap(t(typing === "all" ? "first.stepSpeak" : "first.stepPaste"), "plain", shortcutLabel(hotkey))}</li>
            </ol>
            {chosen.opens && (
              <button type="button" className="btn link first-again" onClick={() => void openTryPlace(chosen.id).catch(() => undefined)}>
                {t("first.openAgain")}
              </button>
            )}
            <div className="first-actions">
              <button type="button" className="btn outline" onClick={() => setSteps(false)}>
                {t("first.back")}
              </button>
              <button type="button" className="btn solid try-now" onClick={onClose}>
                {t("first.done")}
              </button>
            </div>
          </div>
        ) : (
          <div className="first-left">
            <h1>{t("first.title")}</h1>
            <div className="first-list" role="radiogroup" aria-label={t("first.title")}>
              {FIRST_USES.map((use) => (
                <button key={use.id} type="button" role="radio" aria-checked={chosen.id === use.id} className="chip" onClick={() => setChosen(use)}>
                  <use.Icon size={13} strokeWidth={1.6} />
                  {t(use.label)}
                </button>
              ))}
            </div>
            <button type="button" className="btn solid try-now" onClick={tryNow}>
              {t("first.try")}
            </button>
          </div>
        )}
        <div className="first-right">
          <Art key={chosen.picture} name={chosen.picture} />
        </div>
      </div>
    </div>
  );
}
