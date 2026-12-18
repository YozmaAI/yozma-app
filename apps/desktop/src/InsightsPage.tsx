import { Bot, Code, Copy, Download, FileText, Globe, Lock, Mail, MessageSquare, Monitor, Share2, X } from "lucide-react";
import { useCallback, useContext, useEffect, useMemo, useRef, useState } from "react";
import { PageHead, Tabs } from "./PageHead";
import { type Insights, type VoiceProfile, copyText, insights, paceRank, voiceProfile } from "./api";
import { type MessageKey, LocaleContext, useT } from "./i18n";
import { formatDecimal, formatNumber, localDay, longestStreak, monthName, streakDays, weeksOfDays, wordsPerMinute } from "./format";
import { TYPICAL_TYPING_RATE, timesFaster } from "./setup-flow";
import { CATEGORY_LABEL, busiestHour, hourRange, mergeApps, profileSentences, voiceProgress } from "./voice";

const REFRESH_MS = 5000;
const STREAK_WEEKS = 19;
/** A rank further down than this is no boast, so it is not shown. */
const SHOWN_RANK = 50;

const CATEGORY_ICON: Record<string, typeof Bot> = {
  chat: MessageSquare,
  browser: Globe,
  office: FileText,
  email: Mail,
  code: Code,
  ai: Bot,
  notes: FileText,
  other: Monitor,
};

export type InsightsTab = "usage" | "voice";

export function InsightsPage({ tab, onTab }: { tab: InsightsTab; onTab: (tab: InsightsTab) => void }) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const [data, setData] = useState<Insights | null>(null);
  const [problem, setProblem] = useState(false);
  const [sharing, setSharing] = useState(false);
  const [rank, setRank] = useState<number | null>(null);

  const refresh = useCallback(() => {
    insights(new Date().getTimezoneOffset())
      .then((next) => {
        setData(next);
        setProblem(false);
      })
      .catch(() => setProblem(true));
  }, []);

  useEffect(() => {
    refresh();
    const timer = setInterval(refresh, REFRESH_MS);
    return () => clearInterval(timer);
  }, [refresh]);

  // Once a visit: it asks the server, and offline it simply says nothing.
  useEffect(() => {
    paceRank()
      .then(setRank)
      .catch(() => setRank(null));
  }, []);

  const today = localDay(new Date());
  const dayWords = useMemo(() => new Map(data?.days.map((day) => [day.day, day.words]) ?? []), [data]);
  const weeks = useMemo(() => weeksOfDays(today, STREAK_WEEKS), [today]);
  const rate = data ? wordsPerMinute(data.words, data.speakingMs) : null;
  const dayNumbers = data?.days.map((day) => day.day) ?? [];
  const streak = streakDays(dayNumbers, today);
  const best = longestStreak(dayNumbers);
  const peak = Math.max(1, ...(data?.days.map((day) => day.words) ?? [1]));
  const apps = useMemo(() => mergeApps(data?.apps ?? []), [data]);
  const totalAppWords = apps.reduce((sum, app) => sum + app.words, 0);
  const fixes = data?.fixes ?? 0;
  const dictionaryFixes = Math.min(data?.dictionaryFixes ?? 0, fixes);
  const faster = rate ? timesFaster(rate, TYPICAL_TYPING_RATE) : null;

  return (
    <div className="page-inner">
      <PageHead title={t("nav.insights")}>
        <button type="button" className="btn outline" onClick={() => setSharing(true)} disabled={!data || data.words === 0}>
          <Share2 size={13} strokeWidth={1.6} />
          {t("insights.share")}
        </button>
      </PageHead>
      <Tabs
        label={t("nav.insights")}
        current={tab}
        onChange={onTab}
        tabs={[
          { id: "usage", label: t("insights.tabUsage") },
          { id: "voice", label: t("insights.tabVoice") },
        ]}
      />
      {problem && (
        <p className="problem" role="alert">
          {t("insights.problem")}
        </p>
      )}
      {tab === "voice" ? (
        data && <VoiceTab data={data} />
      ) : (
        <div className="insights">
          <section className="tile">
            <strong>{rate ?? "—"}</strong>
            <span className="overline">{t("insights.wpm")}</span>
            <div className="gauge" style={{ "--share": `${Math.min((rate ?? 0) / 200, 1) * 180}deg` } as React.CSSProperties}>
              <div className="gauge-text">
                {faster ? (
                  <>
                    <small>{t("insights.fasterThan")}</small>
                    <b>{formatDecimal(faster, locale)}x</b>
                  </>
                ) : (
                  <small>{t("insights.noRate")}</small>
                )}
              </div>
            </div>
            {rate && rank !== null && rank <= SHOWN_RANK && <span className="rank-chip">{t("insights.rank", { top: rank })}</span>}
          </section>
          <section className="tile">
            <strong>{formatNumber(fixes)}</strong>
            <span className="overline">{t("insights.fixes")}</span>
            <ul className="fix-split">
              <li>
                <b>{formatNumber(fixes - dictionaryFixes)}</b> {t("insights.fixesCleanup")}
              </li>
              <li>
                <b>{formatNumber(dictionaryFixes)}</b> {t("insights.fixesDictionary")}
              </li>
            </ul>
          </section>
          <section className="tile wide">
            <strong>{formatNumber(data?.words ?? 0)}</strong>
            <span className="overline">{t("insights.words")}</span>
            <div className="tile-rule" />
            <p className="tile-note">
              {t("insights.saved", { hours: formatDecimal(data?.savedHours ?? 0, locale) })} · {t("insights.device")}
            </p>
          </section>
          <section className="tile tall">
            <div className="tile-head">
              <h2>{t("insights.apps")}</h2>
              <span className="overline">{t("insights.appsTotal", { count: apps.length })}</span>
            </div>
            {apps.length ? (
              <ul className="app-bars">
                {apps.map((app) => {
                  const Icon = CATEGORY_ICON[app.category] ?? Monitor;
                  const share = totalAppWords ? Math.round((app.words / totalAppWords) * 100) : 0;
                  return (
                    <li key={app.category}>
                      <Icon size={14} strokeWidth={1.6} />
                      <span className="app-track">
                        <span style={{ width: `${Math.max(share, 8)}%` }}>{share}%</span>
                      </span>
                      <span className="overline">
                        {formatNumber(app.words)} {t(CATEGORY_LABEL[app.category] ?? "insights.appOther")}
                      </span>
                    </li>
                  );
                })}
              </ul>
            ) : (
              <p className="tile-note">{t("insights.noApps")}</p>
            )}
          </section>
          <section className="tile tall">
            <div className="tile-head">
              <h2>{t("insights.streak", { days: streak })}</h2>
              <span className="overline">{t("insights.longest", { days: best })}</span>
            </div>
            <div className="heat" role="img" aria-label={t("insights.streak", { days: streak })}>
              <div className="heat-days" aria-hidden="true">
                {t("insights.weekdays")
                  .split(",")
                  .map((name) => (
                    <span key={name}>{name}</span>
                  ))}
              </div>
              <div className="heat-months" aria-hidden="true">
                {weeks.map((week, index) => {
                  const month = new Date(week.monday * 86_400_000).getUTCMonth();
                  const previous = index > 0 ? new Date(weeks[index - 1]!.monday * 86_400_000).getUTCMonth() : -1;
                  return <span key={week.monday}>{month !== previous ? monthName(month, locale) : ""}</span>;
                })}
              </div>
              <div className="heat-grid" aria-hidden="true">
                {weeks.map((week) => (
                  <div key={week.monday} className="heat-week">
                    {week.days.map((day) => {
                      const words = dayWords.get(day) ?? 0;
                      const level = words === 0 ? 0 : Math.ceil((words / peak) * 4);
                      return <i key={day} className={day > today ? "later" : `level-${level}`} title={words ? String(words) : undefined} />;
                    })}
                  </div>
                ))}
              </div>
            </div>
            <div className="heat-legend">
              {t("insights.less")}
              {[1, 2, 3, 4].map((level) => (
                <i key={level} className={`level-${level}`} />
              ))}
              {t("insights.more")}
            </div>
          </section>
        </div>
      )}
      {sharing && data && <ShareSheet words={data.words} rate={rate} streak={streak} hours={data.savedHours} onClose={() => setSharing(false)} />}
    </div>
  );
}

const LOCKED_CARDS: MessageKey[] = ["voice.catchphrase", "voice.activeTime", "voice.activePlace", "voice.topWord", "voice.mostFixed"];

/** Opens at a number of words; until then, how far there is to go and nothing made up. */
function VoiceTab({ data }: { data: Insights }) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const progress = voiceProgress(data.words, data.voiceProfileWords);
  const [profile, setProfile] = useState<VoiceProfile | null>(null);

  useEffect(() => {
    if (!progress.ready) return;
    voiceProfile()
      .then(setProfile)
      .catch(() => setProfile(null));
  }, [progress.ready]);

  if (!progress.ready) {
    return (
      <div className="voice">
        <section className="tile voice-lock">
          <span className="overline">{t("home.voiceTitle")}</span>
          <strong className="voice-left">{t("home.voiceLeft", { words: formatNumber(progress.left) })}</strong>
          <div className="meter" role="progressbar" aria-valuemin={0} aria-valuemax={data.voiceProfileWords} aria-valuenow={data.words}>
            <span style={{ width: `${progress.share * 100}%` }} />
          </div>
          <p className="tile-note">
            {t("voice.progress", { said: formatNumber(data.words), total: formatNumber(data.voiceProfileWords) })} · {t("voice.notify")}
          </p>
          <p className="tile-note">{t("voice.lockedBody")}</p>
        </section>
        <div className="voice-grid locked" aria-hidden="true">
          <section className="tile span-all">
            <span className="overline">{t("home.voiceTitle")}</span>
            <i className="ghost-line" />
            <i className="ghost-line" />
            <i className="ghost-line short" />
          </section>
          {LOCKED_CARDS.map((key) => (
            <section key={key} className="tile">
              <span className="overline">{t(key)}</span>
              <i className="ghost-word" />
              <Lock size={13} strokeWidth={1.6} className="ghost-lock" />
            </section>
          ))}
        </div>
      </div>
    );
  }

  const sentences = profileSentences(data, profile, t, locale);
  const hour = busiestHour(data.hours);
  const place = mergeApps(data.apps)[0];
  const kept = (profile?.dictations ?? 0) > 0;
  const counted = (value: { text: string; count: number } | null | undefined, note: MessageKey, quoted = false) =>
    value ? (
      <>
        <strong className="voice-value">{quoted ? `“${value.text}”` : value.text}</strong>
        <p className="tile-note">{t(note, { count: formatNumber(value.count) })}</p>
      </>
    ) : (
      <p className="tile-note">{kept ? t("voice.notYet") : "—"}</p>
    );

  return (
    <div className="voice">
      <div className="voice-grid">
        <section className="tile span-all">
          <span className="overline">{t("home.voiceTitle")}</span>
          <p className="voice-text">{sentences.join(" ")}</p>
        </section>
        <section className="tile">
          <span className="overline">{t("voice.catchphrase")}</span>
          {counted(profile?.catchphrase, "voice.inDictations", true)}
        </section>
        <section className="tile">
          <span className="overline">{t("voice.activeTime")}</span>
          {hour !== null ? <strong className="voice-value">{hourRange(hour)}</strong> : <p className="tile-note">{t("voice.notYet")}</p>}
        </section>
        <section className="tile">
          <span className="overline">{t("voice.activePlace")}</span>
          {place ? <strong className="voice-value">{t(CATEGORY_LABEL[place.category] ?? "insights.appOther")}</strong> : <p className="tile-note">{t("voice.notYet")}</p>}
        </section>
        <section className="tile">
          <span className="overline">{t("voice.topWord")}</span>
          {counted(profile?.topWord, "voice.inDictations")}
        </section>
        <section className="tile">
          <span className="overline">{t("voice.mostFixed")}</span>
          {counted(profile?.mostFixed, "voice.timesFixed")}
        </section>
      </div>
      {profile && <p className="voice-foot">{kept ? t("voice.privacy", { count: formatNumber(profile.dictations) }) : t("voice.noHistory")}</p>}
    </div>
  );
}

interface ShareSheetProps {
  words: number;
  rate: number | null;
  streak: number;
  hours: number;
  onClose: () => void;
}

/** A picture of someone's own numbers and nothing else: no words they said, no apps they use. */
function ShareSheet({ words, rate, streak, hours, onClose }: ShareSheetProps) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const canvas = useRef<HTMLCanvasElement>(null);
  const [state, setState] = useState<"idle" | "copied" | "failed">("idle");
  const faster = rate ? formatDecimal(timesFaster(rate, TYPICAL_TYPING_RATE), locale) : null;
  const lines = useMemo(
    () => ({
      title: t("insights.cardTitle"),
      words: formatNumber(words),
      wordsLabel: t("home.words"),
      rate: rate ? String(rate) : "—",
      rateLabel: t("home.wpm"),
      streak: String(streak),
      streakLabel: t("home.streak"),
      hours: formatDecimal(hours, locale),
      hoursLabel: t("insights.cardHours"),
      faster: faster ? t("insights.cardFaster", { times: faster }) : "",
    }),
    [t, words, rate, streak, hours, faster, locale],
  );

  useEffect(() => {
    let live = true;
    const logo = new Image();
    logo.src = "/art/logo.png";
    const ready = Promise.all([document.fonts.ready, logo.decode().catch(() => undefined)]);
    void ready.then(() => {
      const context = canvas.current?.getContext("2d");
      if (live && context) drawCard(context, lines, logo.complete && logo.naturalWidth > 0 ? logo : null);
    });
    return () => {
      live = false;
    };
  }, [lines]);

  const copyPicture = async () => {
    const element = canvas.current;
    if (!element) return;
    try {
      const blob = await new Promise<Blob | null>((resolve) => element.toBlob(resolve, "image/png"));
      if (!blob) throw new Error("no picture");
      await navigator.clipboard.write([new ClipboardItem({ "image/png": blob })]);
      setState("copied");
    } catch {
      // WebView2 may refuse pictures: the words alone are still worth sharing.
      try {
        await copyText([lines.title, `${lines.words} ${lines.wordsLabel}`, `${lines.rate} ${lines.rateLabel}`, `${lines.streak} ${lines.streakLabel}`, `${lines.hours} ${lines.hoursLabel}`, lines.faster, "yozma.app"].filter(Boolean).join("\n"));
        setState("copied");
      } catch {
        setState("failed");
      }
    }
  };

  const savePicture = () => {
    const element = canvas.current;
    if (!element) return;
    const link = document.createElement("a");
    link.href = element.toDataURL("image/png");
    link.download = "yozma.png";
    link.click();
  };

  return (
    <div className="scrim" role="dialog" aria-modal="true" aria-label={t("insights.share")} onClick={(event) => event.target === event.currentTarget && onClose()}>
      <div className="dialog wide share-card">
        <button type="button" className="icon-btn dialog-close" aria-label={t("window.close")} onClick={onClose}>
          <X size={15} strokeWidth={1.6} />
        </button>
        <h2>{t("insights.share")}</h2>
        <canvas ref={canvas} width={CARD_W * CARD_SCALE} height={CARD_H * CARD_SCALE} />
        {state === "failed" && (
          <p className="inline-problem" role="alert">
            {t("problem.copy")}
          </p>
        )}
        <div className="dialog-actions">
          <button type="button" className="btn" onClick={savePicture}>
            <Download size={13} strokeWidth={1.6} />
            {t("insights.cardSave")}
          </button>
          <button type="button" className="btn solid" onClick={() => void copyPicture()}>
            <Copy size={13} strokeWidth={1.6} />
            {t(state === "copied" ? "dictation.copied" : "dictation.copy")}
          </button>
        </div>
      </div>
    </div>
  );
}

const CARD_W = 1200;
const CARD_H = 630;
const CARD_SCALE = 2;
const CREAM = "#fdfbf7";
const CREAM_SOFT = "rgba(253, 251, 247, 0.66)";
const CREAM_LINE = "rgba(253, 251, 247, 0.16)";

interface CardLines {
  title: string;
  words: string;
  wordsLabel: string;
  rate: string;
  rateLabel: string;
  streak: string;
  streakLabel: string;
  hours: string;
  hoursLabel: string;
  faster: string;
}

/** Shrinks a font until the text fits, so a long Russian label never runs off the card. */
function fit(context: CanvasRenderingContext2D, text: string, font: (size: number) => string, size: number, max: number) {
  let current = size;
  context.font = font(current);
  while (current > 12 && context.measureText(text).width > max) {
    current -= 2;
    context.font = font(current);
  }
}

/** 1200x630, the size link previews use, drawn at twice that for sharp text on any screen. */
function drawCard(context: CanvasRenderingContext2D, lines: CardLines, logo: HTMLImageElement | null) {
  const pad = 72;
  context.setTransform(CARD_SCALE, 0, 0, CARD_SCALE, 0, 0);
  context.textBaseline = "alphabetic";
  context.textAlign = "left";

  const ground = context.createLinearGradient(0, 0, CARD_W, CARD_H);
  ground.addColorStop(0, "#27604a");
  ground.addColorStop(1, "#153a2a");
  context.fillStyle = ground;
  context.fillRect(0, 0, CARD_W, CARD_H);

  // Two faint rings in the corner, the only ornament.
  context.strokeStyle = "rgba(253, 251, 247, 0.07)";
  context.lineWidth = 2;
  for (const radius of [260, 360]) {
    context.beginPath();
    context.arc(CARD_W - 40, 40, radius, 0, Math.PI * 2);
    context.stroke();
  }

  // Brand row.
  let x = pad;
  if (logo) {
    context.save();
    context.beginPath();
    context.roundRect(pad, 56, 44, 44, 11);
    context.clip();
    context.drawImage(logo, pad, 56, 44, 44);
    context.restore();
    x += 58;
  }
  context.fillStyle = CREAM;
  context.font = "600 28px Onest, sans-serif";
  context.fillText("Yozma", x, 88);
  context.textAlign = "right";
  context.fillStyle = CREAM_SOFT;
  context.font = "500 20px Onest, sans-serif";
  context.fillText("yozma.app", CARD_W - pad, 86);
  context.textAlign = "left";

  // The headline and the one big number.
  context.fillStyle = CREAM_SOFT;
  fit(context, lines.title, (size) => `italic ${size}px Lora, Georgia, serif`, 34, CARD_W - pad * 2);
  context.fillText(lines.title, pad, 184);
  context.fillStyle = CREAM;
  fit(context, lines.words, (size) => `600 ${size}px Onest, sans-serif`, 150, CARD_W * 0.6);
  context.fillText(lines.words, pad, 320);
  const numberEnd = pad + context.measureText(lines.words).width;
  context.fillStyle = CREAM_SOFT;
  fit(context, lines.wordsLabel, (size) => `500 ${size}px Onest, sans-serif`, 26, CARD_W - pad - numberEnd - 18);
  context.fillText(lines.wordsLabel, numberEnd + 18, 318);

  if (lines.faster) {
    context.font = "600 20px Onest, sans-serif";
    const width = context.measureText(lines.faster).width + 36;
    context.fillStyle = CREAM;
    context.beginPath();
    context.roundRect(pad, 352, width, 40, 20);
    context.fill();
    context.fillStyle = "#153a2a";
    context.fillText(lines.faster, pad + 18, 379);
  }

  // Three figures under a hairline.
  const top = 452;
  context.fillStyle = CREAM_LINE;
  context.fillRect(pad, top, CARD_W - pad * 2, 1);
  const column = (CARD_W - pad * 2) / 3;
  const figures: [string, string][] = [
    [lines.rate, lines.rateLabel],
    [lines.streak, lines.streakLabel],
    [lines.hours, lines.hoursLabel],
  ];
  figures.forEach(([value, label], index) => {
    const left = pad + column * index + (index > 0 ? 24 : 0);
    if (index > 0) {
      context.fillStyle = CREAM_LINE;
      context.fillRect(left - 24, top + 30, 1, 100);
    }
    context.fillStyle = CREAM;
    context.font = "600 64px Onest, sans-serif";
    context.fillText(value, left, top + 92);
    context.fillStyle = CREAM_SOFT;
    fit(context, label, (size) => `500 ${size}px Onest, sans-serif`, 22, column - 48);
    context.fillText(label, left, top + 128);
  });
}
