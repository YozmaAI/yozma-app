/** In a browser on another computer, `?mac` shows what a Mac would. Never in a build. */
export const IS_MAC = (typeof navigator !== "undefined" && navigator.userAgent.includes("Mac")) || (import.meta.env.DEV && typeof location !== "undefined" && new URLSearchParams(location.search).has("mac"));

/** The same with `?linux`. Yozma's own page there always says X11, on Wayland too; Android does not. */
export const IS_LINUX = (typeof navigator !== "undefined" && navigator.userAgent.includes("X11; Linux")) || (import.meta.env.DEV && typeof location !== "undefined" && new URLSearchParams(location.search).has("linux"));

/** The dictation key, as the settings keep it: `vk:<code>` for a key, `mouse:x1` or `mouse:x2`. */
export const DEFAULT_HOTKEY = IS_MAC ? "vk:63" : IS_LINUX ? "vk:97" : "vk:20";

/** The one held to talk to a coding assistant, until another is chosen. Right Ctrl, or Right Alt if that one dictates. */
export function assistantKeyFor(hotkey: string, chosen: string): string {
  if (chosen !== hotkey) return chosen;
  return hotkey === "vk:163" ? "vk:165" : "vk:163";
}

/** Talking to a coding assistant is only on Windows so far. */
export const CAN_TALK = !IS_MAC && !IS_LINUX;

/** Only on Windows can a side button of the mouse dictate. */
export const HAS_MOUSE_KEYS = !IS_MAC && !IS_LINUX;

/** Keys held together for a transform, then the one to undo with. */
export const TRANSFORM_KEYS = IS_MAC ? ["⌘", "⌥"] : [IS_LINUX ? "Super" : "Win", "Alt"];
/** Begins and ends a meeting in Kotib. */
export const MEETING_KEYS = IS_MAC ? "⌥⇧K" : "Alt + Shift + K";
export const UNDO_KEYS = IS_MAC ? ["⌘", "Z"] : ["Ctrl", "Z"];

const MAC_KEYS: Record<number, string> = {
  54: "Right ⌘",
  61: "Right ⌥",
  62: "Right Ctrl",
  63: "Fn",
  105: "F13",
  107: "F14",
  113: "F15",
  106: "F16",
  64: "F17",
  79: "F18",
  80: "F19",
  90: "F20",
};

const MAC_CODES: Record<string, number> = { MetaRight: 54, AltRight: 61, ControlRight: 62, F13: 105, F14: 107, F15: 113, F16: 106, F17: 64, F18: 79, F19: 80, F20: 90 };

/** The kernel's codes, which the hook uses on X11 and Wayland alike. */
const LINUX_KEYS: Record<number, string> = { 70: "Scroll Lock", 97: "Right Ctrl", 100: "Right Alt", 119: "Pause" };
for (let key = 13; key <= 24; key++) LINUX_KEYS[170 + key] = `F${key}`;

const LINUX_CODES: Record<string, number> = { ScrollLock: 70, ControlRight: 97, AltRight: 100, Pause: 119 };
for (let key = 13; key <= 24; key++) LINUX_CODES[`F${key}`] = 170 + key;

const KEY_NAMES: Record<number, string> = {
  8: "Backspace",
  9: "Tab",
  19: "Pause",
  20: "Caps Lock",
  32: "Space",
  33: "Page Up",
  34: "Page Down",
  35: "End",
  36: "Home",
  45: "Insert",
  46: "Delete",
  91: "Win",
  92: "Win",
  93: "Menu",
  144: "Num Lock",
  145: "Scroll Lock",
  160: "Left Shift",
  161: "Right Shift",
  162: "Left Ctrl",
  163: "Right Ctrl",
  164: "Left Alt",
  165: "Right Alt",
};

/** What the key is called on screen. The side buttons are named by a message, not here. */
export function shortcutLabel(hotkey: string): string {
  if (IS_MAC) return MAC_KEYS[Number(hotkey.replace("vk:", ""))] ?? "Fn";
  if (IS_LINUX) return LINUX_KEYS[Number(hotkey.replace("vk:", ""))] ?? "Right Ctrl";
  if (hotkey === "mouse:x1") return "Mouse 4";
  if (hotkey === "mouse:x2") return "Mouse 5";
  const code = Number(hotkey.replace("vk:", ""));
  if (KEY_NAMES[code]) return KEY_NAMES[code];
  if (code >= 112 && code <= 135) return `F${code - 111}`;
  if ((code >= 48 && code <= 57) || (code >= 65 && code <= 90)) return String.fromCharCode(code);
  return `#${code}`;
}

/**
 * Letters, digits and Enter would stop being usable for typing, Esc already cancels a dictation,
 * and the Win key belongs to Windows. What is left is safe to take over: Caps Lock, the function
 * keys, Pause, Scroll Lock and the right-hand modifiers nobody leans on.
 */
export function isUsableKey(code: number): boolean {
  if (IS_MAC) return code in MAC_KEYS;
  // The app in front hears the key too here, so it has to be one that does nothing by itself.
  if (IS_LINUX) return code in LINUX_KEYS;
  if (code === 20 || code === 19 || code === 145) return true;
  if (code >= 112 && code <= 135) return true;
  return code === 163 || code === 165 || code === 93;
}

/** The keyboard hook's code for Esc, which ends choosing a key without choosing one. */
export const ESCAPE_CODE = IS_MAC ? 53 : IS_LINUX ? 1 : 27;

/** The hook numbers the side buttons past every key code. */
const HOOK_MOUSE: Record<number, string> = { 0x10001: "mouse:x1", 0x10002: "mouse:x2" };

/** A press the keyboard hook noted while choosing, as the settings keep it, or null if unusable. */
export function hotkeyFromHook(code: number): string | null {
  if (HAS_MOUSE_KEYS && HOOK_MOUSE[code]) return HOOK_MOUSE[code];
  return isUsableKey(code) ? `vk:${code}` : null;
}

/** From a browser key event to the Windows code the hook sees. Null for anything unknown. */
export function virtualKey(code: string): number | null {
  if (IS_MAC) return MAC_CODES[code] ?? null;
  if (IS_LINUX) return LINUX_CODES[code] ?? null;
  if (code === "CapsLock") return 20;
  if (code === "Pause") return 19;
  if (code === "ScrollLock") return 145;
  if (code === "ControlRight") return 163;
  if (code === "AltRight") return 165;
  if (code === "ContextMenu") return 93;
  const fn = /^F(\d{1,2})$/.exec(code);
  if (fn) return 111 + Number(fn[1]);
  return null;
}
