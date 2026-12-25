import { useEffect, useState } from "react";
import { LIST_STEPS } from "./AccessDemo";
import { type Settings, guideHide, settings } from "./api";
import { Art } from "./Art";
import { BarCard, useFold } from "./BarCard";
import { LocaleContext, useT } from "./i18n";
import { useSystemAccess } from "./SystemAccess";

/**
 * The steps of the Mac's permission, out of the bar and over the system's settings, which open right on
 * top of Yozma's own window. It takes nothing but a press on its cross, and closes when all is done.
 */
export function GuideCard() {
  const [current, setCurrent] = useState<Settings | null>(null);
  useEffect(() => {
    settings().then(setCurrent, () => undefined);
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
  const { folding, fold } = useFold(guideHide);
  const done = access?.typing === "all";
  useEffect(() => {
    if (done) fold();
  }, [done, fold]);
  if (access === null) return null;
  if (!access.picker) {
    return (
      <BarCard className="line" folding={folding} closeLabel={t("window.close")} onClose={fold}>
        <Art name="logo.png" />
        <div>
          <strong>{t("access.demoSwitch")}</strong>
          <span>{t("access.guideNote")}</span>
        </div>
      </BarCard>
    );
  }
  return (
    <BarCard className="guide-window" folding={folding} closeLabel={t("window.close")} onClose={fold}>
      <header>
        <Art name="logo.png" />
        <strong>{t("typing.guideTitle")}</strong>
        <span>{t("access.guideNote")}</span>
      </header>
      <ol className="guide-steps">
        {LIST_STEPS.map((key) => (
          <li key={key}>{t(key)}</li>
        ))}
      </ol>
    </BarCard>
  );
}
