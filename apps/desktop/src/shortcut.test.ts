import { describe, expect, it } from "vitest";
import { DEFAULT_HOTKEY, assistantKeyFor, hotkeyFromHook, isUsableKey, shortcutLabel, virtualKey } from "./shortcut";

describe("shortcutLabel", () => {
  it("names keys the way they are printed", () => {
    expect(shortcutLabel(DEFAULT_HOTKEY)).toBe("Caps Lock");
    expect(shortcutLabel("vk:119")).toBe("F8");
    expect(shortcutLabel("vk:163")).toBe("Right Ctrl");
    expect(shortcutLabel("mouse:x1")).toBe("Mouse 4");
  });
});

describe("isUsableKey", () => {
  it("takes only keys nobody needs for typing, as the hook does", () => {
    for (const code of [20, 19, 145, 112, 135, 163, 165, 93]) expect(isUsableKey(code), String(code)).toBe(true);
    for (const code of [13, 27, 32, 65, 91, 160, 0]) expect(isUsableKey(code), String(code)).toBe(false);
  });
});

describe("assistantKeyFor", () => {
  it("is never the key that dictates", () => {
    expect(assistantKeyFor("vk:20", "vk:163")).toBe("vk:163");
    expect(assistantKeyFor("vk:163", "vk:163")).toBe("vk:165");
    expect(assistantKeyFor("vk:119", "vk:119")).toBe("vk:163");
  });
});

describe("hotkeyFromHook", () => {
  it("keeps only what could be chosen anyway", () => {
    expect(hotkeyFromHook(163)).toBe("vk:163");
    expect(hotkeyFromHook(0x10002)).toBe("mouse:x2");
    expect(hotkeyFromHook(65)).toBeNull();
    expect(hotkeyFromHook(27)).toBeNull();
  });
});

describe("virtualKey", () => {
  it("turns a browser's name for a key into the code the hook sees", () => {
    expect(virtualKey("CapsLock")).toBe(20);
    expect(virtualKey("F8")).toBe(119);
    expect(virtualKey("ControlRight")).toBe(163);
    expect(virtualKey("KeyA")).toBeNull();
    expect(virtualKey("ControlLeft")).toBeNull();
  });
});
