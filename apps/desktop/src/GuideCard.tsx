import { X } from "lucide-react";
import { useEffect, useState } from "react";
import { LIST_STEPS } from "./AccessDemo";
import { type Settings, guideHide, settings } from "./api";
import { Art } from "./Art";
import { LocaleContext, useT } from "./i18n";
import { useSystemAccess } from "./SystemAccess";
import { applyTheme } from "./theme";

/**
 * The steps of the Mac's permission in a small window over the system's settings, which open right on
 * top of Yozma's own. It takes nothing but a press on its cross, and the app closes it when all is done.
 */
export function GuideCard() {
  const [current, setCurrent] = useState<Settings | null>(null);
  useEffect(() => {
    settings().then((kept) => {
      applyTheme(kept.theme);
      setCurrent(kept);
    }, () => undefined);
  }, []);
  if (current === null) return null;
  return (
    <LocaleContext.Provider value={current.locale}>
      <Steps />
    </LocaleContext.Provider>
  );
}

function Steps() {
  const t = useT();
  const access = useSystemAccess();
  const done = access?.typing === "all";
  useEffect(() => {
    if (done) void guideHide().catch(() => undefined);
  }, [done]);
  if (access === null) return null;
  return (
    <main className="guide-window">
      <header>
        <Art name="logo.png" />
        {t(access.picker ? "typing.guideTitle" : "typing.switchTitle")}
      </header>
      <button type="button" className="icon-btn" aria-label={t("window.close")} onClick={() => void guideHide().catch(() => undefined)}>
        <X size={15} strokeWidth={1.7} />
      </button>
      {access.picker ? (
        <ol className="guide-steps">
          {LIST_STEPS.map((key) => (
            <li key={key}>{t(key)}</li>
          ))}
        </ol>
      ) : (
        <p>{t("access.demoSwitch")}</p>
      )}
      <footer>{t("access.guideNote")}</footer>
    </main>
  );
}
