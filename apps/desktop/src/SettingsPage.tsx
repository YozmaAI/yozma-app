import { getVersion } from "@tauri-apps/api/app";
import { AudioLines, Check, CircleUser, CreditCard, Laptop, Lock, RefreshCw, ShieldCheck, SlidersHorizontal, Type } from "lucide-react";
import { type ReactNode, useCallback, useEffect, useState } from "react";
import { AccountPanel, PlansDialog, usePlan } from "./AccountPanel";
import { HistorySync } from "./HistorySync";
import { withKeycap } from "./Keycap";
import { Select } from "./Select";
import { MicDialog } from "./MicDialog";
import { ShortcutDialog } from "./ShortcutDialog";
import { TypingDialog, askLabel, useSystemAccess } from "./SystemAccess";
import { type MicDevice, type SettingKey, type Settings, account, assistantSignals, assistantSignalsSet, clearHistory, deleteVoices, micDevices, setVoiceDonation, updateInstall } from "./api";
import { VOICE_CONSENT_VERSION } from "../../../packages/shared/src/plans";
import { LOCALES, LOCALE_NAMES, type MessageKey, useT } from "./i18n";
import { writingSample } from "./setup-flow";
import { CAN_TALK, IS_LINUX, IS_MAC, assistantKeyFor, shortcutLabel } from "./shortcut";
import { useUpdate } from "./use-update";

export type Section = "general" | "speech" | "style" | "system" | "account" | "billing" | "privacy";

interface Shared {
  current: Settings;
  onChoose: (key: SettingKey, value: string) => void;
}

interface SelectProps<K extends SettingKey> extends Shared {
  setting: K;
  label: MessageKey;
  hint?: ReactNode;
  options: { value: Settings[K]; label: string }[];
  disabled?: boolean;
}

function SelectRow<K extends SettingKey>({ setting, label, hint, current, options, onChoose, disabled }: SelectProps<K>) {
  const t = useT();
  return (
    <div className="group-row">
      <div>
        <h3>{t(label)}</h3>
        {hint && <p>{hint}</p>}
      </div>
      <Select className="wide" aria-label={t(label)} value={current[setting]} disabled={disabled} onChange={(event) => onChoose(setting, event.target.value)}>
        {options.map((option) => (
          <option key={option.value} value={option.value}>
            {option.label}
          </option>
        ))}
      </Select>
    </div>
  );
}

export function ToggleRow({ label, hint, on, onChange, disabled }: { label: MessageKey; hint?: MessageKey; on: boolean; onChange: (on: boolean) => void; disabled?: boolean }) {
  const t = useT();
  return (
    <div className="group-row">
      <div>
        <h3>{t(label)}</h3>
        {hint && <p>{t(hint)}</p>}
      </div>
      <button type="button" className="toggle" role="switch" aria-checked={on} aria-label={t(label)} disabled={disabled} onClick={() => onChange(!on)} />
    </div>
  );
}

/** Has Claude Code itself tell when it is done: in its own app there is no other way to know. */
function SignalsRow() {
  const t = useT();
  const [on, setOn] = useState<boolean | null>(null);
  const [failed, setFailed] = useState(false);
  const read = () => assistantSignals().then(setOn, () => setOn(null));
  useEffect(() => void read(), []);
  if (on === null) return null;
  const change = (wanted: boolean) => {
    setOn(wanted);
    assistantSignalsSet(wanted)
      .then(() => setFailed(false))
      .catch(() => setFailed(true))
      .finally(() => void read());
  };
  return (
    <>
      <ToggleRow label="talk.signals" hint="talk.signalsHint" on={on} onChange={change} />
      {failed && (
        <p className="inline-problem" role="alert">
          {t("talk.signalsFailed")}
        </p>
      )}
    </>
  );
}

function General({ current, onChoose }: Shared) {
  const t = useT();
  const shared = { current, onChoose };
  const [dialog, setDialog] = useState<"mic" | "shortcut" | "assistant" | null>(null);
  const [devices, setDevices] = useState<MicDevice[]>([]);

  useEffect(() => {
    micDevices()
      .then(setDevices)
      .catch(() => setDevices([]));
  }, [dialog]);

  const talk = (on: boolean) => {
    const key = assistantKeyFor(current.hotkey, current.assistant_key);
    if (on && key !== current.assistant_key) onChoose("assistant_key", key);
    onChoose("assistant_voice", on ? "on" : "off");
  };

  const micName = devices.find((device) => device.id === current.mic_device)?.name ?? t("settings.micAuto");

  return (
    <>
      <h1>{t("settings.general")}</h1>
      <div className="group">
        <div className="group-row">
          <div>
            <h3>{t("settings.shortcut")}</h3>
            <p>{withKeycap(t("settings.shortcutHint"), "plain", shortcutLabel(current.hotkey))}</p>
          </div>
          <button type="button" className="btn wide" onClick={() => setDialog("shortcut")}>
            {t("settings.change")}
          </button>
        </div>
        {CAN_TALK && current.on_device && <ToggleRow label="talk.title" hint="talk.hint" on={current.assistant_voice === "on"} onChange={talk} />}
        {CAN_TALK && current.on_device && current.assistant_voice === "on" && (
          <div className="group-row">
            <div>
              <h3>{t("talk.key")}</h3>
              <p>{withKeycap(t("talk.keyHint"), "plain", shortcutLabel(current.assistant_key))}</p>
            </div>
            <button type="button" className="btn wide" onClick={() => setDialog("assistant")}>
              {t("settings.change")}
            </button>
          </div>
        )}
        {CAN_TALK && current.on_device && current.assistant_voice === "on" && <SignalsRow />}
        <div className="group-row">
          <div>
            <h3>{t("settings.microphone")}</h3>
            <p>{micName}</p>
          </div>
          <button type="button" className="btn wide" onClick={() => setDialog("mic")}>
            {t("settings.change")}
          </button>
        </div>
        <SelectRow {...shared} setting="locale" label="settings.locale" options={LOCALES.map((locale) => ({ value: locale, label: LOCALE_NAMES[locale] }))} />
        <SelectRow
          {...shared}
          setting="theme"
          label="settings.theme"
          options={[
            { value: "system", label: t("settings.themeSystem") },
            { value: "light", label: t("settings.themeLight") },
            { value: "dark", label: t("settings.themeDark") },
          ]}
        />
      </div>
      {dialog === "mic" && <MicDialog current={current} onChoose={onChoose} onClose={() => setDialog(null)} />}
      {dialog === "shortcut" && <ShortcutDialog current={current} onChoose={onChoose} onClose={() => setDialog(null)} />}
      {dialog === "assistant" && <ShortcutDialog setting="assistant_key" current={current} onChoose={onChoose} onClose={() => setDialog(null)} />}
    </>
  );
}

/** How speech is heard and how the words come out: languages, the model, live text, the alphabet. */
function Speech({ current, onChoose }: Shared) {
  const t = useT();
  const shared = { current, onChoose };
  return (
    <>
      <h1>{t("settings.speechPage")}</h1>
      <div className="group">
        <SelectRow
          {...shared}
          setting="language_hints"
          label="settings.speech"
          hint={t("settings.speechNote")}
          options={[
            { value: "uz-UZ,en-US", label: t("settings.speechUzbek") },
            { value: "ru-RU,en-US", label: t("settings.speechRussian") },
          ]}
        />
        {current.on_device && <PlusSpeech {...shared} />}
        <div className="group-row">
          <div>
            <h3>{t("settings.script")}</h3>
            <p>{writingSample({ script: current.script, apostrophe: current.apostrophe })}</p>
          </div>
          <Select
            className="wide"
            aria-label={t("settings.script")}
            value={current.script === "cyrillic" ? "cyrillic" : current.apostrophe}
            onChange={(event) => {
              const choice = event.target.value;
              onChoose("script", choice === "cyrillic" ? "cyrillic" : "latin");
              if (choice !== "cyrillic") onChoose("apostrophe", choice);
            }}
          >
            <option value="new">{t("settings.scriptNew")}: ö, ğ, ş, ç</option>
            <option value="official">{t("settings.scriptOld")}: oʻ, gʻ, sh, ch</option>
            <option value="ascii">{t("settings.scriptOld")}: o', g', sh, ch</option>
            <option value="cyrillic">{t("settings.scriptCyrillic")}</option>
          </Select>
        </div>
        {/* A key heard cannot be made to write another letter on Linux, which has layouts of its own. */}
        {!IS_LINUX && (
          <div className="group-row">
            <div>
              <h3>{t("settings.alphabetKeyboard")}</h3>
              <p>{t("settings.alphabetKeyboardHint", { key: IS_MAC ? "Right ⌥" : "Right Alt" })}</p>
            </div>
            <button
              type="button"
              className="toggle"
              role="switch"
              aria-checked={current.new_alphabet_keyboard === "on"}
              aria-label={t("settings.alphabetKeyboard")}
              onClick={() => onChoose("new_alphabet_keyboard", current.new_alphabet_keyboard === "on" ? "off" : "on")}
            />
          </div>
        )}
      </div>
    </>
  );
}

/**
 * Builds that hear on the computer only. Plus and Pro see the words while speaking and may put the
 * cloud model first; Free sees both switched off, as the engine treats them, with the way to Plus.
 * The backend decides what the plan allows; this only shows it.
 */
function PlusSpeech({ current, onChoose }: Shared) {
  const t = useT();
  const plan = usePlan();
  const [plansOpen, setPlansOpen] = useState(false);
  const locked = plan === "free";
  return (
    <>
      {locked && (
        <div className="group-row">
          <div className="style-lock" role="note">
            <Lock size={15} strokeWidth={1.6} />
            <p>{t("settings.plusLocked")}</p>
            <button type="button" className="btn" onClick={() => setPlansOpen(true)}>
              {t("usage.plans")}
            </button>
          </div>
        </div>
      )}
      <ToggleRow
        label="settings.liveText"
        hint="settings.liveTextHint"
        on={!locked && current.live_text === "on"}
        disabled={locked}
        onChange={(on) => onChoose("live_text", on ? "on" : "off")}
      />
      <SelectRow
        current={locked ? { ...current, speech_engine: "device" } : current}
        onChoose={onChoose}
        setting="speech_engine"
        label="settings.engine"
        hint={t("settings.engineHint")}
        disabled={locked}
        options={[
          { value: "device", label: t("settings.engineDevice") },
          { value: "cloud", label: t("settings.engineCloud") },
        ]}
      />
      {plansOpen && <PlansDialog onClose={() => setPlansOpen(false)} />}
    </>
  );
}

/** On a Mac: whether the text is typed for the person, and the way to change that. */
function TypingRow() {
  const t = useT();
  const access = useSystemAccess();
  const [helping, setHelping] = useState(false);
  const close = useCallback(() => setHelping(false), []);
  if (access === null) return null;
  const typed = access.typing === "all";
  return (
    <div className="group-row">
      <div>
        <h3>{t("settings.typing")}</h3>
        <p>{t(typed ? "settings.typingOn" : access.typing === "chosen" ? "mac.typingChosen" : "settings.typingOff")}</p>
      </div>
      {!typed && (
        <button type="button" className="btn wide" onClick={() => setHelping(true)}>
          {t(access.typing === "chosen" ? "typing.fix" : askLabel(access))}
        </button>
      )}
      {helping && <TypingDialog access={access} onClose={close} />}
    </div>
  );
}

function System({ current, onChoose }: Shared) {
  const t = useT();
  return (
    <>
      <h1>{t("settings.system")}</h1>
      <h2 className="group-title">{t("settings.appGroup")}</h2>
      <div className="group">
        <ToggleRow label="settings.startup" on={current.launch_at_login === "on"} onChange={(on) => onChoose("launch_at_login", on ? "on" : "off")} />
        <TypingRow />
        <SelectRow
          current={current}
          onChoose={onChoose}
          setting="bar_position"
          label="settings.barPosition"
          options={[
            { value: "bottom", label: t("settings.barBottom") },
            { value: "top", label: t("settings.barTop") },
          ]}
        />
      </div>
      <h2 className="group-title">{t("settings.soundGroup")}</h2>
      <div className="group">
        <ToggleRow label="settings.sounds" on={current.sounds === "on"} onChange={(on) => onChoose("sounds", on ? "on" : "off")} />
      </div>
    </>
  );
}

/** One choice for every app: the engine keeps a key per kind of app, so all four are set. */
export const STYLE_KEYS = ["style_personal", "style_work", "style_email", "style_other"] as const;
export type StyleRule = "formal" | "casual" | "very_casual";
export type StyleChoice = StyleRule | "own";

/** How long a description of one's own style may be; the engine's MAX_OWN_STYLE_CHARS. */
export const MAX_OWN_STYLE = 500;

/** "Official" rewrote words through a model and is gone; a choice left from it reads as Formal. */
export function styleRule(value: string): StyleRule {
  return value === "casual" || value === "very_casual" ? value : "formal";
}

/** What the menu shows: the rules, or one's own style, which a model applies. */
export function styleChoice(value: string): StyleChoice {
  return value === "own" ? "own" : styleRule(value);
}

/**
 * The engine's own rule (yozma-text, style.rs), so the sample shows what really happens: Casual
 * drops the last full stop, Very casual also the capital a sentence start gave a word.
 */
export function styled(text: string, rule: StyleRule): string {
  if (rule === "formal") return text;
  const noStop = text.endsWith(".") && !text.endsWith("..") ? text.slice(0, -1) : text;
  if (rule === "casual") return noStop;
  let out = "";
  let atStart = true;
  let afterEnd = false;
  const chars = [...noStop];
  chars.forEach((ch, index) => {
    if (/\s/u.test(ch) && afterEnd) {
      atStart = true;
      afterEnd = false;
    }
    if (atStart && /\p{L}/u.test(ch)) {
      atStart = false;
      const next = chars[index + 1] ?? "";
      out += next !== next.toLocaleLowerCase() ? ch : ch.toLocaleLowerCase();
      return;
    }
    if (/[\p{L}\p{N}]/u.test(ch)) {
      atStart = false;
      afterEnd = false;
    }
    out += ch;
    if (/[.!?…]/u.test(ch)) afterEnd = true;
  });
  return out;
}

const STYLE_LABELS: Record<StyleChoice, MessageKey> = {
  formal: "settings.styleFormal",
  casual: "settings.styleCasual",
  very_casual: "settings.styleVeryCasual",
  own: "settings.styleOwn",
};

const STYLE_BODIES: Record<StyleChoice, MessageKey> = {
  formal: "settings.styleFormalBody",
  casual: "settings.styleCasualBody",
  very_casual: "settings.styleVeryCasualBody",
  own: "settings.styleOwnBody",
};

/**
 * The three styles are for everyone. The own style is a model's rewrite, for Plus and Pro, and only
 * while the cloud model hears; elsewhere the engine writes Formal, so Free sees Formal chosen.
 */
export function ownStyleState(plan: string | null, current: Pick<Settings, "on_device" | "speech_engine">): "locked" | "needsCloud" | "on" {
  if (plan === "free") return "locked";
  return current.on_device && current.speech_engine !== "cloud" ? "needsCloud" : "on";
}

function Style({ current, onChoose }: Shared) {
  const t = useT();
  const plan = usePlan();
  const [plansOpen, setPlansOpen] = useState(false);
  const own = ownStyleState(plan, current);
  const picked = styleChoice(current.style_other);
  const chosen = picked === "own" && own === "locked" ? "formal" : picked;
  const [described, setDescribed] = useState(current.style_own);
  useEffect(() => setDescribed(current.style_own), [current.style_own]);
  const save = () => {
    const text = described.trim();
    if (text !== current.style_own) onChoose("style_own", text);
  };
  return (
    <>
      <h1>{t("settings.style")}</h1>
      <div className="group">
        <div className="group-row">
          <div>
            <h3>{t("settings.style")}</h3>
            <p>{t("settings.styleHint")}</p>
          </div>
          <Select
            className="wide"
            aria-label={t("settings.style")}
            value={chosen}
            onChange={(event) => {
              // The own style is for paid plans: on Free the choice opens the plans instead.
              if (event.target.value === "own" && own === "locked") {
                setPlansOpen(true);
                return;
              }
              for (const key of STYLE_KEYS) onChoose(key, event.target.value);
            }}
          >
            {(Object.keys(STYLE_LABELS) as StyleChoice[]).map((rule) => (
              <option key={rule} value={rule}>
                {rule === "own" && own === "locked" ? `${t(STYLE_LABELS[rule])} · Plus` : t(STYLE_LABELS[rule])}
              </option>
            ))}
          </Select>
        </div>
        {own === "locked" && (
          <div className="group-row">
            <div className="style-lock" role="note">
              <Lock size={15} strokeWidth={1.6} />
              <p>{t("settings.styleOwnLocked")}</p>
              <button type="button" className="btn" onClick={() => setPlansOpen(true)}>
                {t("usage.plans")}
              </button>
            </div>
          </div>
        )}
        {chosen === "own" ? (
          <div className="group-row stacked">
            {own === "needsCloud" && (
              <p className="muted" role="note">
                {t("settings.styleOwnCloud")}
              </p>
            )}
            <div>
              <h3>{t("settings.styleOwnLabel")}</h3>
              <p>{t(STYLE_BODIES.own)}</p>
            </div>
            <textarea
              className="field tall"
              rows={3}
              maxLength={MAX_OWN_STYLE}
              aria-label={t("settings.styleOwnLabel")}
              placeholder={t("settings.styleOwnHint")}
              value={described}
              onChange={(event) => setDescribed(event.target.value)}
              onBlur={save}
            />
            {described.trim() === "" && <p className="muted">{t("settings.styleOwnEmpty")}</p>}
          </div>
        ) : (
          <div className="group-row">
            <div>
              <h3>{t("settings.styleSample")}</h3>
              <p>{styled(t("settings.styleSampleText"), chosen)}</p>
              <p>{t(STYLE_BODIES[chosen])}</p>
            </div>
          </div>
        )}
      </div>
      {plansOpen && <PlansDialog onClose={() => setPlansOpen(false)} />}
    </>
  );
}

function Privacy({ current, onChoose }: Shared) {
  const t = useT();
  const [problem, setProblem] = useState<string | null>(null);
  const [cleared, setCleared] = useState(false);
  const [synced, setSynced] = useState(false);

  const clear = async () => {
    try {
      await clearHistory();
      setProblem(null);
      setCleared(true);
    } catch {
      setProblem(t("problem.clear"));
    }
  };

  return (
    <>
      <h1>{t("settings.privacy")}</h1>
      {problem && (
        <p className="problem" role="alert">
          {problem}
        </p>
      )}
      <div className="group">
        <SelectRow
          current={current}
          onChoose={onChoose}
          setting="retention"
          label="settings.retention"
          options={[
            { value: "never", label: t("settings.retentionNever") },
            { value: "day", label: t("settings.retentionDay") },
            { value: "month", label: t("settings.retentionMonth") },
            { value: "forever", label: t("settings.retentionForever") },
          ]}
        />
        <ToggleRow label="settings.saveAudio" hint="settings.saveAudioHint" on={current.save_audio === "on"} onChange={(on) => onChoose("save_audio", on ? "on" : "off")} />
        <ToggleRow label="settings.learnWords" hint="settings.learnWordsHint" on={current.dictionary_learning === "on"} onChange={(on) => onChoose("dictionary_learning", on ? "on" : "off")} />
        <ToggleRow label="settings.usageCounts" hint="settings.usageCountsHint" on={current.usage_counts === "on"} onChange={(on) => onChoose("usage_counts", on ? "on" : "off")} />
        <div className="group-row">
          <div>
            <h3>{t("settings.clearTitle")}</h3>
            {synced && <p>{t("settings.clearSyncedHint")}</p>}
          </div>
          <button type="button" className="btn wide" disabled={cleared} onClick={() => void clear()}>
            {t(cleared ? "settings.cleared" : "dictation.clear")}
          </button>
        </div>
      </div>
      <p className="group-note">{t(synced ? "settings.privacyNoteSynced" : "settings.privacyNote")}</p>
      <HistorySync onSynced={setSynced} />
      <VoiceDonation initial={current.voice_donation === "on"} />
    </>
  );
}

/**
 * Off until someone reads what it means and says yes. The backend records every answer first;
 * a no deletes every voice already given, and deleting works without saying no.
 */
function VoiceDonation({ initial }: { initial: boolean }) {
  const t = useT();
  const [on, setOn] = useState(initial);
  const [open, setOpen] = useState<boolean | null>(null);
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState(false);
  const [deleted, setDeleted] = useState<number | null>(null);

  useEffect(() => {
    account()
      .then((current) => setOpen(current.voiceDonationEnabled))
      .catch(() => setOpen(false));
  }, []);

  const answer = async (granted: boolean) => {
    setBusy(true);
    try {
      await setVoiceDonation(granted, VOICE_CONSENT_VERSION);
      setOn(granted);
      setProblem(false);
      setAsking(false);
      if (!granted) setDeleted(null);
    } catch {
      setProblem(true);
    } finally {
      setBusy(false);
    }
  };

  const remove = async () => {
    setBusy(true);
    try {
      setDeleted(await deleteVoices());
      setProblem(false);
    } catch {
      setProblem(true);
    } finally {
      setBusy(false);
    }
  };

  const closed = open === false && !on;
  return (
    <>
      <h2 className="group-title">{t("donate.section")}</h2>
      {problem && (
        <p className="problem" role="alert">
          {t("problem.donate")}
        </p>
      )}
      <div className="group">
        <div className="group-row">
          <div>
            <h3>{t("settings.donateVoice")}</h3>
            <p>{t(closed ? "settings.donateVoiceClosed" : "settings.donateVoiceHint")}</p>
          </div>
          <button
            type="button"
            className="toggle"
            role="switch"
            aria-checked={on}
            aria-label={t("settings.donateVoice")}
            disabled={busy || closed || open === null}
            onClick={() => (on ? void answer(false) : setAsking(true))}
          />
        </div>
        <div className="group-row">
          <div>
            <h3>{t("settings.donateDelete")}</h3>
            {deleted !== null && <p role="status">{t("settings.donateDeleted", { count: deleted })}</p>}
          </div>
          <button type="button" className="btn wide" disabled={busy || open === null} onClick={() => void remove()}>
            {t("settings.donateDeleteButton")}
          </button>
        </div>
      </div>
      {asking && (
        <div className="scrim" role="dialog" aria-modal="true" aria-labelledby="donate-title" onClick={(event) => event.target === event.currentTarget && setAsking(false)}>
          <div className="dialog donate-dialog">
            <h2 id="donate-title">{t("donate.title")}</h2>
            <ul className="donate-points">
              <li>{t("donate.what")}</li>
              <li>{t("donate.why")}</li>
              <li>{t("donate.where")}</li>
              <li>{t("donate.control")}</li>
            </ul>
            <div className="dialog-actions">
              <button type="button" className="btn outline" onClick={() => setAsking(false)}>
                {t("donate.cancel")}
              </button>
              <button type="button" className="btn solid" disabled={busy} onClick={() => void answer(true)}>
                {t("donate.agree")}
              </button>
            </div>
          </div>
        </div>
      )}
    </>
  );
}

interface SettingsSheetProps extends Shared {
  section: Section;
  onSection: (section: Section) => void;
  onClose: () => void;
}

export function SettingsSheet({ section, onSection, current, onChoose, onClose }: SettingsSheetProps) {
  const t = useT();
  const [version, setVersion] = useState("");
  const { step, percent, look } = useUpdate();
  const shared = { current, onChoose };

  const updateHint = t(step === "found" ? "update.install" : step === "latest" ? "update.latest" : step === "failed" ? "notice.updateFailed" : "update.check");

  useEffect(() => {
    getVersion()
      .then(setVersion)
      .catch(() => setVersion(""));
  }, []);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const item = (id: Section, label: MessageKey, icon: ReactNode) => (
    <button type="button" className={section === id ? "nav-item chosen" : "nav-item"} aria-current={section === id ? "page" : undefined} onClick={() => onSection(id)}>
      {icon}
      {t(label)}
    </button>
  );

  return (
    <div className="scrim" role="dialog" aria-modal="true" aria-label={t("nav.settings")} onClick={(event) => event.target === event.currentTarget && onClose()}>
      <div className="sheet">
        <nav className="sheet-side">
          <span className="overline">{t("nav.settings")}</span>
          {item("general", "settings.general", <SlidersHorizontal size={15} strokeWidth={1.6} />)}
          {item("speech", "settings.speechPage", <AudioLines size={15} strokeWidth={1.6} />)}
          {item("style", "settings.style", <Type size={15} strokeWidth={1.6} />)}
          {item("system", "settings.system", <Laptop size={15} strokeWidth={1.6} />)}
          <div className="gap" />
          <span className="overline">{t("settings.account")}</span>
          {item("account", "settings.account", <CircleUser size={15} strokeWidth={1.6} />)}
          {item("billing", "settings.billing", <CreditCard size={15} strokeWidth={1.6} />)}
          {item("privacy", "settings.privacy", <ShieldCheck size={15} strokeWidth={1.6} />)}
          <span className="sheet-version">
            <span>{percent !== null ? t("notice.updateLoading", { percent }) : <>Yozma {version && `v${version}`}</>}</span>
            <button
              type="button"
              className={step === "working" ? "turning" : undefined}
              aria-label={updateHint}
              title={updateHint}
              disabled={step === "working"}
              onClick={() => void (step === "found" ? updateInstall() : look())}
            >
              {step === "latest" ? <Check size={13} strokeWidth={1.8} /> : <RefreshCw size={13} strokeWidth={1.8} />}
            </button>
          </span>
        </nav>
        <div className="sheet-body">
          {section === "general" && <General {...shared} />}
          {section === "speech" && <Speech {...shared} />}
          {section === "style" && <Style {...shared} />}
          {section === "system" && <System {...shared} />}
          {section === "privacy" && <Privacy {...shared} />}
          {section === "account" && (
            <>
              <h1>{t("settings.account")}</h1>
              <AccountPanel />
            </>
          )}
          {section === "billing" && (
            <>
              <h1>{t("settings.billing")}</h1>
              <AccountPanel part="billing" />
            </>
          )}
        </div>
      </div>
    </div>
  );
}
