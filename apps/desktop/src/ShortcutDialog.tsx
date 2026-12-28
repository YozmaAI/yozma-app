import { Mouse, Pencil, X } from "lucide-react";
import { useEffect, useState } from "react";
import { type SettingKey, type Settings, fnKeyFree, openKeyboardSettings, shortcutCaptureStart, shortcutCaptureStop, shortcutCaptureTake } from "./api";
import { useT } from "./i18n";
import { DEFAULT_HOTKEY, ESCAPE_CODE, HAS_MOUSE_KEYS, IS_MAC, assistantKeyFor, hotkeyFromHook, isUsableKey, shortcutLabel, virtualKey } from "./shortcut";

const FN_HOTKEY = "vk:63";
/** Right Option, on which macOS does nothing of its own. */
export const FN_FREE_KEY = "vk:61";
/** How macOS names the choice, as its Keyboard settings show it. */
const FN_SETTING = "“Press 🌐 key to” → “Do Nothing”";
const POLL_MS = 50;

/** Whether Fn dictates while macOS also does a job of its own on it. */
export function useFnBusy(hotkey: string): boolean {
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (!IS_MAC || hotkey !== FN_HOTKEY) {
      setBusy(false);
      return;
    }
    let live = true;
    const check = () =>
      fnKeyFree()
        .then((free) => live && setBusy(!free))
        .catch(() => live && setBusy(false));
    void check();
    // Coming back from System Settings shows the change at once.
    window.addEventListener("focus", check);
    return () => {
      live = false;
      window.removeEventListener("focus", check);
    };
  }, [hotkey]);
  return busy;
}

/** That setting is the user's: it is only read here, and the button opens the page where they can change it. */
function FnHint({ hotkey }: { hotkey: string }) {
  const t = useT();
  const busy = useFnBusy(hotkey);
  if (!busy) return null;
  return (
    <div className="inline-problem shortcut-fn" role="note">
      <p>{t("shortcut.fnBusy", { setting: FN_SETTING })}</p>
      <button type="button" className="btn" onClick={() => void openKeyboardSettings()}>
        {t("shortcut.openKeyboard")}
      </button>
    </div>
  );
}

interface ShortcutDialogProps {
  /** Which key is being chosen: the one that dictates, or the one that talks to a coding assistant. */
  setting?: "hotkey" | "assistant_key";
  current: Settings;
  onChoose: (key: SettingKey, value: string) => void;
  onClose: () => void;
}

export function ShortcutDialog({ setting = "hotkey", current, onChoose, onClose }: ShortcutDialogProps) {
  const t = useT();
  const [listening, setListening] = useState(false);
  const [refused, setRefused] = useState<"reserved" | "taken" | null>(null);
  const forAssistant = setting === "assistant_key";
  const chosen = current[setting];
  const usual = forAssistant ? assistantKeyFor(current.hotkey, "vk:163") : DEFAULT_HOTKEY;
  const taken = forAssistant ? current.hotkey : current.assistant_voice === "on" ? current.assistant_key : null;
  const label = shortcutLabel(chosen);

  useEffect(() => {
    if (!listening) return;
    const choose = (hotkey: string) => {
      setListening(false);
      if (hotkey === taken) return setRefused("taken");
      setRefused(null);
      onChoose(setting, hotkey);
    };
    // The app's own keyboard hook hears keys a page never gets: Fn, and the key that dictates now.
    let live = true;
    void shortcutCaptureStart().catch(() => undefined);
    const poll = setInterval(() => {
      void shortcutCaptureTake()
        .then((code) => {
          if (!live || code === null) return;
          if (code === ESCAPE_CODE) return setListening(false);
          const hotkey = hotkeyFromHook(code);
          if (hotkey) return choose(hotkey);
          setRefused("reserved");
          // One press per capture: listen for the next try.
          void shortcutCaptureStart().catch(() => undefined);
        })
        .catch(() => undefined);
    }, POLL_MS);
    const onKey = (event: KeyboardEvent) => {
      event.preventDefault();
      event.stopPropagation();
      if (event.key === "Escape") {
        setListening(false);
        return;
      }
      const code = virtualKey(event.code);
      if (code === null || !isUsableKey(code)) {
        setRefused("reserved");
        return;
      }
      choose(`vk:${code}`);
    };
    const onMouse = (event: MouseEvent) => {
      if (!HAS_MOUSE_KEYS || (event.button !== 3 && event.button !== 4)) return;
      event.preventDefault();
      choose(event.button === 3 ? "mouse:x1" : "mouse:x2");
    };
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("mouseup", onMouse, true);
    return () => {
      live = false;
      clearInterval(poll);
      void shortcutCaptureStop().catch(() => undefined);
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("mouseup", onMouse, true);
    };
  }, [listening, onChoose, setting, taken]);

  return (
    <div className="scrim" role="dialog" aria-modal="true" aria-label={t(forAssistant ? "talk.title" : "shortcut.title")} onClick={(event) => event.target === event.currentTarget && onClose()}>
      <div className="dialog wide shortcut-dialog">
        <button type="button" className="icon-btn dialog-close" aria-label={t("window.close")} onClick={onClose}>
          <X size={15} strokeWidth={1.6} />
        </button>
        <h2>{t(forAssistant ? "talk.title" : "shortcut.title")}</h2>
        <p className="muted">{t(forAssistant ? "talk.body" : "shortcut.body")}</p>
        <div className="shortcut-row">
          <div>
            <h3>{t(forAssistant ? "talk.pushTitle" : "shortcut.pushTitle")}</h3>
            <p>{t("shortcut.pushBody")}</p>
          </div>
          <div className="shortcut-value">
            {listening ? <span className="muted">{t("shortcut.capture")}</span> : <kbd>{label}</kbd>}
            <button type="button" className="icon-btn" aria-label={t("settings.change")} onClick={() => setListening(true)}>
              <Pencil size={13} strokeWidth={1.6} />
            </button>
          </div>
        </div>
        {!forAssistant && (
          <div className="shortcut-row">
            <div>
              <h3>{t("shortcut.handsTitle")}</h3>
              <p>{t("shortcut.handsBody")}</p>
            </div>
            <div className="shortcut-value">
              <small className="muted">{t("shortcut.doubleTap")}</small>
              <kbd>{label}</kbd>
            </div>
          </div>
        )}
        {refused && (
          <p className="inline-problem" role="alert">
            {t(refused === "taken" ? "shortcut.taken" : IS_MAC ? "shortcut.reservedMac" : "shortcut.reserved")}
          </p>
        )}
        <FnHint hotkey={current.hotkey} />
        {HAS_MOUSE_KEYS && (
          <p className="shortcut-mouse muted">
            <Mouse size={13} strokeWidth={1.6} />
            {t("shortcut.mouseHint")}
          </p>
        )}
        <div className="dialog-actions spread">
          <button type="button" className="btn" disabled={chosen === usual || usual === taken} onClick={() => onChoose(setting, usual)}>
            {t("shortcut.reset")}
          </button>
          <button type="button" className="btn solid" onClick={onClose}>
            {t("dialog.done")}
          </button>
        </div>
      </div>
    </div>
  );
}
