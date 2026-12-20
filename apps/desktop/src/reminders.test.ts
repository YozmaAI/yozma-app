import { describe, expect, it } from "vitest";
import type { Note } from "./api";
import { translator } from "./i18n";
import { arrangeNotes, describeReminder, fromInputValue, fromSpoken, localNow, quickChoices, reminderState, toInputValue } from "./reminders";

const note = (id: number, extra: Partial<Note> = {}): Note => ({
  id,
  body: `eslatma ${id}`,
  createdAt: 0,
  updatedAt: 0,
  remindAt: null,
  repeat: null,
  done: false,
  pinned: false,
  ...extra,
});

describe("reminders on the Notes page", () => {
  it("offers in an hour, this evening while it is still ahead, and tomorrow morning", () => {
    const afternoon = new Date(2026, 11, 19, 14, 20, 35);
    expect(quickChoices(afternoon)).toEqual([
      { id: "hour", at: new Date(2026, 11, 19, 15, 20).getTime() },
      { id: "evening", at: new Date(2026, 11, 19, 19, 0).getTime() },
      { id: "morning", at: new Date(2026, 11, 20, 9, 0).getTime() },
    ]);
    const evening = new Date(2026, 11, 31, 18, 45);
    expect(quickChoices(evening).map((choice) => choice.id)).toEqual(["hour", "morning"]);
    expect(quickChoices(evening).at(-1)?.at).toBe(new Date(2027, 0, 1, 9, 0).getTime());
  });

  it("takes a time the core heard on this computer's clock", () => {
    const now = new Date(2026, 1, 3, 8, 5);
    expect(localNow(now)).toEqual({ year: 2026, month: 2, day: 3, hour: 8, minute: 5 });
    expect(fromSpoken({ at: { year: 2026, month: 2, day: 4, hour: 9, minute: 30 }, repeat: "weekly" })).toEqual({
      at: new Date(2026, 1, 4, 9, 30).getTime(),
      repeat: "weekly",
    });
  });

  it("reads and writes the time field without shifting it", () => {
    const at = new Date(2026, 6, 9, 7, 3).getTime();
    expect(toInputValue(at)).toBe("2026-07-09T07:03");
    expect(fromInputValue(toInputValue(at))).toBe(at);
    expect(fromInputValue("")).toBeNull();
  });

  it("says when in words", () => {
    const t = translator("en");
    const now = new Date(2026, 11, 19, 14, 0);
    expect(describeReminder({ at: new Date(2026, 11, 19, 19, 0).getTime(), repeat: null }, now, "en", t)).toBe("Today, 19:00");
    expect(describeReminder({ at: new Date(2026, 11, 20, 9, 0).getTime(), repeat: "daily" }, now, "en", t)).toBe("Tomorrow, 09:00 · Every day");
    expect(describeReminder({ at: new Date(2026, 11, 24, 9, 0).getTime(), repeat: null }, now, "en", t)).toContain("09:00");
  });

  it("keeps ticked-off notes under the open ones, in the core's order", () => {
    const list = [note(1, { pinned: true }), note(2, { done: true }), note(3), note(4, { done: true, pinned: true })];
    expect(arrangeNotes(list).map((item) => item.id)).toEqual([1, 3, 2, 4]);
  });

  it("shows a reminder gone by, but never one on a done note", () => {
    expect(reminderState(note(1), 100)).toBe("none");
    expect(reminderState(note(1, { remindAt: 50 }), 100)).toBe("past");
    expect(reminderState(note(1, { remindAt: 50, repeat: "daily" }), 100)).toBe("set");
    expect(reminderState(note(1, { remindAt: 150 }), 100)).toBe("set");
    expect(reminderState(note(1, { remindAt: 150, done: true }), 100)).toBe("none");
  });
});
