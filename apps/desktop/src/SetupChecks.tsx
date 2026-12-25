import { ArrowLeftRight, Pencil } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { type SettingKey, type Settings, type SystemAccess, keyState, keyTestStart, keyTestStop, micLevel, micTestStart, micTestStop, openMicSettings } from "./api";
import { withKeycap } from "./Keycap";
import { type MessageKey, useT } from "./i18n";
import { MicDialog } from "./MicDialog";
import { HEARD_LEVEL, SPEECH_LANGUAGES, type SpeechLanguage, hintsFor, languageOf, micProblem } from "./setup-flow";
import type { StepProps } from "./SetupAbout";
import { FN_FREE_KEY, ShortcutDialog, useFnBusy } from "./ShortcutDialog";
import { IS_MAC, shortcutLabel } from "./shortcut";

const POLL_MS = 100;
const KEY_FLASH_MS = 300;
const HINT_AFTER_MS = 7000;
const HELP_AFTER_MS = 14_000;
const METER_BARS = 13;

interface CheckProps extends StepProps {
  current: Settings;
  onChoose: (key: SettingKey, value: string) => void;
}

/** A question on one card in the middle, over a quiet page. */
function Floor({ nav, title, lead, children, under }: { nav: React.ReactNode; title: React.ReactNode; lead: React.ReactNode; children: React.ReactNode; under?: React.ReactNode }) {
  return (
    <div className="setup-body floor">
      {nav}
      <div className="floor-inner">
        <h1>{title}</h1>
        <p className="lead">{lead}</p>
        {children}
        <div className="floor-under" role="status">
          {under}
        </div>
      </div>
    </div>
  );
}

/** Fills from the left, as loud as the voice is. */
export function Meter({ level }: { level: number }) {
  const lit = level > 0.04 ? Math.min(Math.ceil(level * METER_BARS * 1.25), METER_BARS) : 0;
  return (
    <div className="voice-meter" role="meter" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(level * 100)}>
      {Array.from({ length: METER_BARS }, (_, index) => (
        <i key={index} className={index < lit ? "on" : undefined} />
      ))}
    </div>
  );
}

export function MicStep({ nav, current, onChoose, onNext, mic }: CheckProps & { mic: SystemAccess["mic"] | null }) {
  const t = useT();
  const [level, setLevel] = useState(0);
  const [failure, setFailure] = useState<string | null>(null);
  const [heard, setHeard] = useState(false);
  const [choosing, setChoosing] = useState(false);
  const blocked = mic === "blocked";

  useEffect(() => {
    // The picker has a meter of its own, and the microphone is only opened once.
    if (choosing) return;
    void micTestStart().catch(() => undefined);
    const timer = setInterval(() => {
      void micLevel().then((reading) => {
        setLevel(reading.level);
        setFailure(reading.failure);
        if (reading.level >= HEARD_LEVEL) setHeard(true);
      }, () => undefined);
    }, POLL_MS);
    return () => {
      clearInterval(timer);
      void micTestStop().catch(() => undefined);
    };
  }, [choosing, blocked]);

  const problem = blocked ? "denied" : micProblem(failure);
  return (
    <Floor nav={nav} title={t("setup.micTitle")} lead={t("setup.micBody")}>
      <section className="float-card">
        {problem ? (
          <div className="problem" role="alert">
            <p>{t(problem === "missing" ? "setup.micMissing" : problem === "busy" ? "setup.micBusy" : IS_MAC ? "mac.micBlocked" : "setup.micDenied")}</p>
            {(problem === "denied" || problem === "other") && (
              <button type="button" className="btn" onClick={() => void openMicSettings()}>
                {t("setup.micOpenSettings")}
              </button>
            )}
          </div>
        ) : (
          <>
            <h2>{t(mic === "not_asked" ? "mac.micAsking" : "setup.micQuestion")}</h2>
            <div className="well">
              <Meter level={level} />
            </div>
          </>
        )}
        <div className="float-actions">
          <button type="button" className="btn" onClick={() => setChoosing(true)}>
            {t("setup.micChange")}
          </button>
          <button type="button" className="btn solid" data-action="next" disabled={!heard} onClick={onNext}>
            {t("setup.yes")}
          </button>
        </div>
      </section>
      {choosing && <MicDialog current={current} onChoose={onChoose} onClose={() => setChoosing(false)} />}
    </Floor>
  );
}

const LANGUAGE_NAME: Record<SpeechLanguage, MessageKey> = { uz: "settings.speechUzbek", ru: "settings.speechRussian" };
/** Rounded, in megabytes on disk. Both models come inside the app. */
const MODEL_MB = 39;

export function LanguagesStep({ nav, current, onChoose, onNext }: CheckProps) {
  const t = useT();
  const [choosing, setChoosing] = useState(false);
  const language = languageOf(current.language_hints);
  return (
    <Floor nav={nav} title={t("lang.title")} lead={t("lang.lead")} under={language === "uz" ? t("setup.langMixed") : undefined}>
      <section className="float-card">
        <h2>{t("lang.selected")}</h2>
        <div className="well">
          <button type="button" className="lang-pill" onClick={() => setChoosing(true)}>
            {t(LANGUAGE_NAME[language])}
            <ArrowLeftRight size={13} strokeWidth={2} />
          </button>
        </div>
        <div className="float-actions">
          <button type="button" className="btn" onClick={() => setChoosing(true)}>
            {t("lang.change")}
          </button>
          <button type="button" className="btn solid" data-action="next" onClick={onNext}>
            {t("setup.next")}
          </button>
        </div>
      </section>
      {choosing && <LanguageDialog current={current} onChoose={onChoose} onClose={() => setChoosing(false)} />}
    </Floor>
  );
}

function LanguageDialog({ current, onChoose, onClose }: Omit<CheckProps, "nav" | "onNext"> & { onClose: () => void }) {
  const t = useT();
  const [chosen, setChosen] = useState(() => languageOf(current.language_hints));
  const save = () => {
    if (hintsFor(chosen) !== current.language_hints) onChoose("language_hints", hintsFor(chosen));
    onClose();
  };
  return (
    <div className="scrim" role="dialog" aria-modal="true" aria-label={t("lang.dialog")} onClick={(event) => event.target === event.currentTarget && onClose()}>
      <div className="dialog wide lang-dialog">
        <h2>{t("lang.dialog")}</h2>
        <p className="muted">{t("lang.lead")}</p>
        <div className="lang-sides">
          <div className="lang-grid" role="radiogroup" aria-label={t("lang.dialog")}>
            {SPEECH_LANGUAGES.map((language) => (
              <button key={language} type="button" role="radio" aria-checked={chosen === language} className="lang-tile" onClick={() => setChosen(language)}>
                <b>{t(LANGUAGE_NAME[language])}</b>
                {current.on_device && <small>{t("setup.langOnDevice", { size: MODEL_MB })}</small>}
              </button>
            ))}
          </div>
          <div className="lang-chosen">
            <small>{t("lang.selected")}</small>
            <b>{t(LANGUAGE_NAME[chosen])}</b>
          </div>
        </div>
        <div className="dialog-actions">
          <button type="button" className="btn solid" onClick={save}>
            {t("lang.save")}
          </button>
        </div>
      </div>
    </div>
  );
}

export function KeyStep({ nav, current, onChoose, onNext }: CheckProps) {
  const t = useT();
  const [held, setHeld] = useState(false);
  const [presses, setPresses] = useState(0);
  // A tap can come and go between two looks at the key, and it still has to show.
  const [flash, setFlash] = useState(false);
  const [waited, setWaited] = useState<"no" | "hint" | "help">("no");
  const [broken, setBroken] = useState(false);
  const [changing, setChanging] = useState(false);
  const label = shortcutLabel(current.hotkey);
  const fnBusy = useFnBusy(current.hotkey);
  const pressed = presses > 0;

  useEffect(() => {
    // While the dialog is open the key is being chosen, not tried.
    if (changing) return;
    setPresses(0);
    keyTestStart().catch(() => setBroken(true));
    const timer = setInterval(() => {
      keyState().then((key) => {
        setHeld(key.held);
        setPresses(key.presses);
      }, () => setBroken(true));
    }, POLL_MS);
    return () => {
      clearInterval(timer);
      void keyTestStop().catch(() => undefined);
    };
  }, [changing, current.hotkey]);

  useEffect(() => {
    if (presses === 0) return;
    setFlash(true);
    const timer = setTimeout(() => setFlash(false), KEY_FLASH_MS);
    return () => clearTimeout(timer);
  }, [presses]);

  useEffect(() => {
    if (pressed || changing) return setWaited("no");
    const hint = setTimeout(() => setWaited("hint"), HINT_AFTER_MS);
    const help = setTimeout(() => setWaited("help"), HELP_AFTER_MS);
    return () => {
      clearTimeout(hint);
      clearTimeout(help);
    };
  }, [pressed, changing, current.hotkey]);

  const change = useCallback(() => setChanging(true), []);
  return (
    <Floor
      nav={nav}
      title={t("setup.keyTitle")}
      lead={withKeycap(t("setup.keyBody"), "plain", label)}
      under={
        broken ? (
          t("setup.keyProblem")
        ) : fnBusy ? (
          <>
            {t("try.fnBusy")}{" "}
            <button type="button" className="btn link" onClick={() => onChoose("hotkey", FN_FREE_KEY)}>
              {t("try.fnSwitch")}
            </button>
          </>
        ) : waited === "help" ? (
          t(IS_MAC ? "mac.keyHelp" : "setup.keyHelp")
        ) : undefined
      }
    >
      <div className="key-stand">
        {waited !== "no" && (
          <span className="key-hint" role="status">
            {t("key.press")}
          </span>
        )}
        <section className="float-card">
          <h2>{t("setup.keyQuestion")}</h2>
          <div className="well">
            <span className={held || flash ? "big-key lit" : "big-key"}>{label}</span>
          </div>
          <div className="float-actions">
            <button type="button" className="btn link" onClick={change}>
              <Pencil size={13} strokeWidth={1.6} />
              {t("setup.keyEdit")}
            </button>
            <span className="spring" />
            <button type="button" className="btn" onClick={change}>
              {t("setup.no")}
            </button>
            <button type="button" className="btn solid" data-action="next" disabled={!pressed} onClick={onNext}>
              {t("setup.yes")}
            </button>
          </div>
        </section>
      </div>
      {changing && <ShortcutDialog current={current} onChoose={onChoose} onClose={() => setChanging(false)} />}
    </Floor>
  );
}
