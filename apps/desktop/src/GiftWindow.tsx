import { Download, Share2, X } from "lucide-react";
import { type CSSProperties, type PointerEvent, useEffect, useState } from "react";
import { type GiftCard, type Settings, giftCard, giftClose, giftOpen, giftSave, settings } from "./api";
import { Art } from "./Art";
import { formatDate, formatNumber } from "./format";
import { type GiftWords, ROSETTE, giftPicture } from "./gift-picture";
import { type Locale, LocaleContext, useT } from "./i18n";
import { withEmphasis } from "./Keycap";
import { Confetti, Swoosh, useCountUp } from "./SetupFinale";
import { applyTheme } from "./theme";

const TILT_DEG = 13;
const COUNT_AFTER_MS = 750;
const COUNT_MS = 1700;

const titled = (plan: string) => plan.charAt(0).toUpperCase() + plan.slice(1);

/** A gift from Yozma, in a window that came up by itself: closed at first, and turned over to open. */
export function GiftWindow() {
  const [gift, setGift] = useState<GiftCard | null>(null);
  const [current, setCurrent] = useState<Settings | null>(null);
  useEffect(() => {
    void Promise.all([giftCard(), settings()]).then(
      ([found, chosen]) => {
        if (!found) return void giftClose(false);
        applyTheme("light");
        document.documentElement.lang = chosen.locale;
        setCurrent(chosen);
        setGift(found);
      },
      () => void giftClose(false),
    );
  }, []);
  if (!gift || !current) return null;
  return (
    <LocaleContext.Provider value={current.locale}>
      <Gift gift={gift} locale={current.locale} />
    </LocaleContext.Provider>
  );
}

function Gift({ gift, locale }: { gift: GiftCard; locale: Locale }) {
  const t = useT();
  const [state, setState] = useState<"closed" | "opening" | "open">("closed");
  const [until, setUntil] = useState<number | null>(null);
  const [failed, setFailed] = useState(false);
  const opened = state === "open";
  const plan = titled(gift.plan);

  const open = async () => {
    if (state !== "closed") return;
    setState("opening");
    setFailed(false);
    try {
      setUntil(await giftOpen());
      setState("open");
    } catch {
      setFailed(true);
      setState("closed");
    }
  };

  return (
    <main className={`gift-window ${state}`}>
      <div className="gift-bar" data-tauri-drag-region />
      <button type="button" className="icon-btn gift-close" aria-label={t("window.close")} onClick={() => void giftClose(false)}>
        <X size={16} strokeWidth={1.7} />
      </button>
      <section className="gift-words" key={opened ? "open" : "closed"}>
        <p className="gift-over">{t("gift.over")}</p>
        {opened ? (
          <>
            <h1>{withEmphasis(gift.kotib ? t("gift.title") : t("gift.titlePlan", { days: gift.days, plan }))}</h1>
            <p>{t(gift.kotib ? "gift.body" : "gift.bodyPlan", { days: gift.days, plan })}</p>
            {until !== null && <p className="gift-until">{t("gift.until", { plan, date: formatDate(until, locale) })}</p>}
            <div className="gift-actions">
              {gift.kotib && (
                <button type="button" className="btn solid" onClick={() => void giftClose(true)}>
                  {t("gift.kotib")}
                </button>
              )}
              <Share gift={gift} plan={plan} />
            </div>
          </>
        ) : (
          <>
            <h1>{withEmphasis(t("gift.sealed"))}</h1>
            <p>{t("gift.sealedBody")}</p>
            <div className="gift-actions">
              <button type="button" className="btn solid" disabled={state === "opening"} onClick={() => void open()}>
                {t(state === "opening" ? "gift.opening" : "gift.open")}
              </button>
            </div>
            {failed && (
              <p className="problem" role="alert">
                {t("gift.problem")}
              </p>
            )}
          </>
        )}
      </section>
      <Turning opened={opened} onOpen={() => void open()}>
        {opened && <Front gift={gift} plan={plan} />}
      </Turning>
      {opened && <Confetti />}
    </main>
  );
}

/** The card follows the pointer as if it were held in the hand. */
function Turning({ opened, onOpen, children }: { opened: boolean; onOpen: () => void; children: React.ReactNode }) {
  const [lean, setLean] = useState<CSSProperties>({});
  const follow = (event: PointerEvent<HTMLDivElement>) => {
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const box = event.currentTarget.getBoundingClientRect();
    const [x, y] = [(event.clientX - box.left) / box.width, (event.clientY - box.top) / box.height];
    setLean({ "--lean-x": `${(0.5 - y) * TILT_DEG}deg`, "--lean-y": `${(x - 0.5) * TILT_DEG}deg`, "--light-x": `${x * 100}%`, "--light-y": `${y * 100}%` } as CSSProperties);
  };
  return (
    <div className="gift-stage" style={lean} onPointerMove={follow} onPointerLeave={() => setLean({})}>
      <div className="gift-lean">
        <div className="gift-turn">
          <div className="gift-side back" aria-hidden="true" onClick={opened ? undefined : onOpen}>
            <Rosette />
            <i className="gift-ribbon" />
            <span className="gift-seal">
              <Art name="logo.png" />
            </span>
          </div>
          <div className="gift-side front">{children}</div>
        </div>
      </div>
    </div>
  );
}

const Rosette = () => (
  <svg className="gift-rosette" viewBox="-100 -100 200 200" fill="none" aria-hidden="true">
    {ROSETTE.map((turn) => (
      <ellipse key={turn} rx={96} ry={41} transform={`rotate(${turn})`} />
    ))}
  </svg>
);

function Front({ gift, plan }: { gift: GiftCard; plan: string }) {
  const t = useT();
  const shown = useCountUp(gift.words, COUNT_AFTER_MS, COUNT_MS);
  const lasts = t("gift.plan", { plan, days: gift.days });
  // Before a first word there is nothing to count: the plan itself is the big word.
  const [number, caption] = gift.words > 0 ? [formatNumber(shown), t("gift.words")] : [plan, lasts];
  const length = gift.words > 0 ? formatNumber(gift.words).length : 0;
  return (
    <>
      <Rosette />
      <Swoosh />
      <header>
        <Art name="logo.png" />
        <b>Yozma</b>
        {gift.kotib && <span>{t("gift.first")}</span>}
      </header>
      <div className={length > 7 ? "gift-number long" : "gift-number"} aria-label={gift.words > 0 ? `${formatNumber(gift.words)} ${caption}` : caption}>
        <strong aria-hidden="true">{number}</strong>
        <small aria-hidden="true">{caption}</small>
      </div>
      <footer>
        {gift.name && <b>{gift.name}</b>}
        {gift.words > 0 && <span>{lasts}</span>}
      </footer>
      <i className="gift-sheen" />
    </>
  );
}

/** The card as a picture: to the clipboard, ready to be pasted into a chat, or into a file. */
function Share({ gift, plan }: { gift: GiftCard; plan: string }) {
  const t = useT();
  const [said, setSaid] = useState<string | null>(null);
  const lasts = t("gift.plan", { plan, days: gift.days });
  const words: GiftWords = {
    // On a picture for others it is the person speaking.
    ...(gift.words > 0 ? { number: formatNumber(gift.words), caption: t("gift.wordsMine"), plan: lasts } : { number: plan, caption: lasts, plan: null }),
    name: gift.name,
    badge: gift.kotib ? t("gift.first") : null,
  };
  const save = async () => {
    try {
      const path = await giftSave(new Uint8Array(await (await giftPicture(words)).arrayBuffer()));
      setSaid(t("gift.saved", { path }));
    } catch {
      setSaid(t("history.actionFailed"));
    }
  };
  const copy = async () => {
    try {
      // The picture is handed over unfinished: a Mac allows this only within the click itself.
      await navigator.clipboard.write([new ClipboardItem({ "image/png": giftPicture(words) })]);
      setSaid(t("gift.copied"));
    } catch {
      // Not every system lets a page put a picture there.
      await save();
    }
  };
  return (
    <>
      <button type="button" className="btn soft gift-share" onClick={() => void copy()}>
        <Share2 size={14} strokeWidth={1.7} />
        {t("gift.share")}
      </button>
      <button type="button" className="icon-btn" aria-label={t("gift.save")} title={t("gift.save")} onClick={() => void save()}>
        <Download size={15} strokeWidth={1.7} />
      </button>
      {said && (
        <p className="gift-said" role="status">
          {said}
        </p>
      )}
    </>
  );
}
