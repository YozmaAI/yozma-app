import { Check } from "lucide-react";
import { useEffect, useState } from "react";
import { type NewsCard, type Settings, newsAnswer, newsCard, newsClose, newsPicture, newsShown, settings } from "./api";
import { Art } from "./Art";
import { LocaleContext, useT } from "./i18n";
import { withEmphasis } from "./Keycap";
import { answersAtOnce, canSend, paragraphs } from "./news";
import { PopupWindow, Rosette } from "./PopupWindow";
import { applyTheme } from "./theme";

const THANKS_MS = 1600;
const MAX_TEXT = 500;

/** News or a question from Yozma, in a window that came up by itself. */
export function NewsWindow() {
  const [news, setNews] = useState<NewsCard | null>(null);
  const [current, setCurrent] = useState<Settings | null>(null);
  useEffect(() => {
    void Promise.all([newsCard(), settings()]).then(
      ([found, chosen]) => {
        if (!found) return void newsClose(null);
        applyTheme("light");
        document.documentElement.lang = chosen.locale;
        setCurrent(chosen);
        setNews(found);
      },
      () => void newsClose(null),
    );
  }, []);
  // Told once the words are on the screen, not when the window was asked for.
  useEffect(() => {
    if (news) void newsShown().catch(() => {});
  }, [news]);
  if (!news || !current) return null;
  return (
    <LocaleContext.Provider value={current.locale}>
      <News news={news} />
    </LocaleContext.Provider>
  );
}

export function News({ news }: { news: NewsCard }) {
  const [thanked, setThanked] = useState(false);
  useEffect(() => {
    if (!thanked) return;
    const timer = setTimeout(() => void newsClose(null), THANKS_MS);
    return () => clearTimeout(timer);
  }, [thanked]);
  const answer = (choice: string | null, text: string) => {
    setThanked(true);
    void newsAnswer(choice, text.trim() || null).catch(() => {});
  };
  return (
    <PopupWindow className={`news-window look-${news.look}${news.kind === "question" ? " asks" : ""}`} onClose={() => void newsClose(null)}>
      <section className="popup-words news-words" key={thanked ? "thanks" : "news"}>
        {thanked ? (
          <Thanks />
        ) : (
          <>
            <div className="news-text">
              {news.over && <p className="popup-over">{news.over}</p>}
              <h1>{withEmphasis(news.title)}</h1>
              {paragraphs(news.body).map((part, index) => (
                <p key={index}>{part}</p>
              ))}
            </div>
            {news.kind === "question" ? <Question news={news} onAnswer={answer} /> : <Buttons news={news} />}
          </>
        )}
      </section>
      <Side news={news} />
    </PopupWindow>
  );
}

function Thanks() {
  const t = useT();
  return (
    <div className="news-thanks" role="status">
      <span className="news-tick">
        <Check size={26} strokeWidth={2} />
      </span>
      <h1>{t("news.thanks")}</h1>
      <p>{t("news.thanksBody")}</p>
    </div>
  );
}

function Buttons({ news }: { news: NewsCard }) {
  const t = useT();
  if (news.buttons.length === 0) {
    return (
      <div className="popup-actions">
        <button type="button" className="btn solid" onClick={() => void newsClose(null)}>
          {t("news.ok")}
        </button>
      </div>
    );
  }
  return (
    <div className="popup-actions">
      {news.buttons.map((button, index) => (
        <button key={button.id} type="button" className={index === 0 ? "btn solid" : "btn soft"} onClick={() => void newsClose(button.id)}>
          {button.label}
        </button>
      ))}
    </div>
  );
}

function Question({ news, onAnswer }: { news: NewsCard; onAnswer: (choice: string | null, text: string) => void }) {
  const t = useT();
  const [chosen, setChosen] = useState<string | null>(null);
  const [text, setText] = useState("");
  const atOnce = answersAtOnce(news);
  return (
    <div className="news-answers">
      {news.options.length > 0 && (
        <div className={news.options.length > 3 ? "news-options two" : "news-options"} role="group" aria-label={news.title.replaceAll("*", "")}>
          {news.options.map((option) => (
            <button
              key={option.id}
              type="button"
              className="news-option"
              aria-pressed={atOnce ? undefined : chosen === option.id}
              onClick={() => (atOnce ? onAnswer(option.id, "") : setChosen(chosen === option.id ? null : option.id))}
            >
              {option.label}
            </button>
          ))}
        </div>
      )}
      {news.write && <textarea rows={news.options.length > 0 ? 2 : 4} maxLength={MAX_TEXT} placeholder={t("news.write")} aria-label={t("news.write")} value={text} onChange={(event) => setText(event.target.value)} />}
      {(news.write || news.buttons.length > 0) && (
        <div className="popup-actions">
          {news.write && (
            <button type="button" className="btn solid" disabled={!canSend(chosen, text)} onClick={() => onAnswer(chosen, text)}>
              {t("news.send")}
            </button>
          )}
          {news.buttons.map((button) => (
            <button key={button.id} type="button" className="btn soft" onClick={() => void newsClose(button.id)}>
              {button.label}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

/** The picture that came with the news; without one, a drawn side in the news' look. */
function Side({ news }: { news: NewsCard }) {
  const [picture, setPicture] = useState<string | null>(null);
  useEffect(() => {
    if (news.picture) void newsPicture().then(setPicture, () => {});
  }, [news]);
  return (
    <aside className="news-side" aria-hidden="true">
      <Rosette />
      <span className="news-seal">
        <Art name="logo.png" />
      </span>
      {picture && <img className="news-picture" src={picture} alt="" onError={() => setPicture(null)} />}
    </aside>
  );
}
