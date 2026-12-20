import type { Note, NoteRepeat, SpokenTime } from "./api";
import { formatDate, formatTimeOfDay, localDay } from "./format";
import type { Locale, Translate } from "./i18n";

/** A note's reminder as the page edits it. */
export interface ReminderChoice {
  /** Milliseconds since 1970. */
  at: number;
  repeat: NoteRepeat | null;
}

/** The hour "this evening" and "tomorrow morning" mean. */
export const EVENING_HOUR = 19;
export const MORNING_HOUR = 9;

export type QuickChoice = "hour" | "evening" | "morning";

/** The quick choices that still make sense now, with their times. "This evening" goes once it is evening. */
export function quickChoices(now: Date): { id: QuickChoice; at: number }[] {
  const inHour = new Date(now.getTime() + 60 * 60_000);
  inHour.setSeconds(0, 0);
  const evening = new Date(now.getFullYear(), now.getMonth(), now.getDate(), EVENING_HOUR, 0);
  const morning = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1, MORNING_HOUR, 0);
  const choices: { id: QuickChoice; at: number }[] = [{ id: "hour", at: inHour.getTime() }];
  if (evening.getTime() - now.getTime() >= 30 * 60_000) choices.push({ id: "evening", at: evening.getTime() });
  choices.push({ id: "morning", at: morning.getTime() });
  return choices;
}

/** The computer's clock now, as the core reads a spoken time against it. */
export function localNow(now: Date) {
  return { year: now.getFullYear(), month: now.getMonth() + 1, day: now.getDate(), hour: now.getHours(), minute: now.getMinutes() };
}

/** A time the core heard in a note, as a reminder on this computer's clock. */
export function fromSpoken(spoken: SpokenTime): ReminderChoice {
  const { year, month, day, hour, minute } = spoken.at;
  return { at: new Date(year, month - 1, day, hour, minute).getTime(), repeat: spoken.repeat };
}

/** For an `<input type="datetime-local">`, on this computer's clock. */
export function toInputValue(ms: number): string {
  const date = new Date(ms);
  const two = (value: number) => String(value).padStart(2, "0");
  return `${date.getFullYear()}-${two(date.getMonth() + 1)}-${two(date.getDate())}T${two(date.getHours())}:${two(date.getMinutes())}`;
}

/** `null` for an empty or unreadable field. */
export function fromInputValue(value: string): number | null {
  const match = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})$/.exec(value);
  if (!match) return null;
  const [year, month, day, hour, minute] = match.slice(1).map(Number) as [number, number, number, number, number];
  return new Date(year, month - 1, day, hour, minute).getTime();
}

/** "Today, 19:00", "Tomorrow, 09:00" or a date and time, and how often. */
export function describeReminder(choice: ReminderChoice, now: Date, locale: Locale, t: Translate): string {
  const time = formatTimeOfDay(choice.at);
  const days = localDay(new Date(choice.at)) - localDay(now);
  const when =
    days === 0 ? t("notes.remindToday", { time }) : days === 1 ? t("notes.remindTomorrow", { time }) : `${formatDate(choice.at, locale)}, ${time}`;
  if (choice.repeat === "daily") return `${when} · ${t("notes.repeatDaily")}`;
  if (choice.repeat === "weekly") return `${when} · ${t("notes.repeatWeekly")}`;
  return when;
}

/** A note's reminder, if it has one. */
export function reminderOf(note: Note): ReminderChoice | null {
  return note.remindAt === null ? null : { at: note.remindAt, repeat: note.repeat };
}

/** Open notes first, pinned on top as the core keeps them; ticked-off ones after, in the same order. */
export function arrangeNotes(notes: Note[]): Note[] {
  return [...notes.filter((note) => !note.done), ...notes.filter((note) => note.done)];
}

/** What a reminder still waiting looks like on the list: due soon, gone past, or set. */
export function reminderState(note: Note, now: number): "none" | "past" | "set" {
  if (note.remindAt === null || note.done) return "none";
  return note.remindAt < now && note.repeat === null ? "past" : "set";
}
