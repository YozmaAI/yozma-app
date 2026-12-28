import type { CalendarEvent, CalendarLink, Meeting, MeetingCommand, MeetingPerson, MeetingSummary, MeetingTemplate, MeetingTurn } from "./api";
import { clock } from "./files";
import { dayKey, formatDay, formatTimeOfDay, localDay } from "./format";
import type { Locale, MessageKey, Translate } from "./i18n";

/** Sentences of one speaker in a row, shown under one name. */
export interface SpokenBlock {
  side: MeetingTurn["side"];
  person: number | null;
  startMs: number;
  text: string;
  /** The sentences of it, each as it came. */
  said: MeetingTurn[];
}

/** After this long a quiet, the same speaker's words start anew, with their own time. */
const NEW_BLOCK_MS = 60_000;

/** In the order things were said: a long sentence is heard after a short one that began later. */
export function withTurn(turns: readonly MeetingTurn[], turn: MeetingTurn): MeetingTurn[] {
  const later = turns.findIndex((other) => other.startMs > turn.startMs);
  const at = later === -1 ? turns.length : later;
  return [...turns.slice(0, at), turn, ...turns.slice(at)];
}

export function blocksOf(turns: readonly MeetingTurn[]): SpokenBlock[] {
  const blocks: SpokenBlock[] = [];
  for (const turn of turns) {
    const last = blocks[blocks.length - 1];
    const person = turn.person ?? null;
    if (last && last.side === turn.side && last.person === person && turn.startMs - last.startMs < NEW_BLOCK_MS) {
      last.text += ` ${turn.text}`;
      last.said.push(turn);
    } else blocks.push({ side: turn.side, person, startMs: turn.startMs, text: turn.text, said: [turn] });
  }
  return blocks;
}

type Said = Pick<Meeting, "turns" | "people">;

/** The numbers of those told apart, in order. */
export const numbersOf = (turns: readonly MeetingTurn[]): number[] =>
  [...new Set(turns.flatMap((turn) => turn.person ?? []))].sort((one, other) => one - other);

export const givenName = (people: readonly MeetingPerson[], person: number): string => people.find((one) => one.person === person)?.name ?? "";

/** What to call whoever is speaking. A number tells nothing when there is only one, so that one is "them". */
export function speakerNames({ turns, people }: Said, t: Translate) {
  const several = numbersOf(turns).length > 1;
  return ({ side, person }: Pick<MeetingTurn, "side" | "person">): string => {
    if (side === "you") return t("kotib.you");
    if (person == null) return t("kotib.them");
    return givenName(people, person) || t(several ? "kotib.person" : "kotib.them", { n: person });
  };
}

/** As the app does it: an empty name takes the name away. */
export function withName(people: readonly MeetingPerson[], person: number, name: string): MeetingPerson[] {
  const others = people.filter((one) => one.person !== person);
  return name === "" ? others : [...others, { person, name }].sort((one, other) => one.person - other.person);
}

/** As the app does it: all that `from` said becomes `into`'s, who keeps their own name. */
export const withMerged = <T extends Said>(meeting: T, from: number, into: number): T => ({
  ...meeting,
  turns: meeting.turns.map((turn) => (turn.person === from ? { ...turn, person: into } : turn)),
  people: withName(meeting.people, from, ""),
});

const sameName = (name: string) => name.trim().replace(/\s+/g, " ").toLowerCase();

/** Those invited whose name nobody has yet, each once. */
export function freeGuests({ guests, people }: Pick<Meeting, "guests" | "people">): string[] {
  const seen = new Set(["", ...people.map((one) => sameName(one.name))]);
  return guests.filter((guest) => {
    const name = sameName(guest);
    if (seen.has(name)) return false;
    seen.add(name);
    return true;
  });
}

/** Two names and how many more there are. A third is named too: "and 1 more" is no shorter. */
export function guestsShort(guests: readonly string[], t: Translate): string {
  if (guests.length <= 3) return guests.join(", ");
  return t("calendar.guestsMore", { names: guests.slice(0, 2).join(", "), count: guests.length - 2 });
}

type Span = Pick<CalendarEvent, "startAt" | "endAt">;
const DAY_MS = 86_400_000;

export const goingOn = ({ startAt, endAt }: Span, now: number): boolean => startAt <= now && now < endAt;

/** The day and the hours. The day it ends is said only when it lasts a day or longer. */
export function eventWhen({ startAt, endAt }: Span, now: Date, locale: Locale, t: Translate): string {
  const at = (ms: number) => {
    const day = dayKey(ms, now);
    return `${day.id === localDay(now) + 1 ? t("calendar.tomorrow") : formatDay(day, locale, t)}, ${formatTimeOfDay(ms)}`;
  };
  if (endAt <= startAt) return at(startAt);
  if (endAt - startAt >= DAY_MS) return `${at(startAt)} – ${at(endAt)}`;
  return `${at(startAt)}–${formatTimeOfDay(endAt)}`;
}

/** What is wrong with a calendar already connected. */
export const LINK_PROBLEMS: Record<NonNullable<CalendarLink["problem"]>, MessageKey> = {
  offline: "calendar.linkOffline",
  gone: "calendar.linkGone",
  not_calendar: "calendar.linkNotCalendar",
};

const CONNECT_PROBLEMS: Record<string, MessageKey> = {
  bad_link: "calendar.badLink",
  offline: "calendar.offline",
  gone: "calendar.gone",
  not_calendar: "calendar.notCalendar",
  full: "calendar.full",
  known: "calendar.known",
};
export const connectProblem = (code: unknown): MessageKey => CONNECT_PROBLEMS[String(code)] ?? "calendar.failed";

export const TEMPLATE_NAMES: Record<MeetingTemplate, MessageKey> = {
  general: "kotib.kindGeneral",
  oneOnOne: "kotib.kindOneOnOne",
  standUp: "kotib.kindStandUp",
  sales: "kotib.kindSales",
  interview: "kotib.kindInterview",
  lecture: "kotib.kindLecture",
};
export const COMMAND_NAMES: Record<MeetingCommand, MessageKey> = {
  followUp: "kotib.writeFollowUp",
  teamUpdate: "kotib.writeTeamUpdate",
  todos: "kotib.writeTodos",
  brief: "kotib.writeBrief",
  outline: "kotib.writeOutline",
};

/** Tells one answer of a meeting from the others: they only ever get more. */
export const answerKey = (index: number) => `answer-${index}`;

/** Who does it and by when, as far as the meeting said. */
export const stepNote = (step: MeetingSummary["nextSteps"][number]) => [step.owner, step.due].filter((part) => part?.trim()).join(", ");

export function summaryText(summary: MeetingSummary, t: Translate): string {
  const list = (title: string, lines: string[]) => (lines.length === 0 ? "" : [title, ...lines.map((line) => `- ${line}`)].join("\n"));
  return [
    summary.tldr.trim(),
    list(t("kotib.decisions"), summary.decisions.map((point) => point.text)),
    list(
      t("kotib.nextSteps"),
      summary.nextSteps.map((step) => (stepNote(step) ? `${step.action} (${stepNote(step)})` : step.action)),
    ),
    ...summary.topics.map((topic) => list(topic.title, topic.points.map((point) => point.text))),
    list(t("kotib.openQuestions"), summary.openQuestions.map((point) => point.text)),
  ]
    .filter((part) => part !== "")
    .join("\n\n");
}

const START_PROBLEMS: Record<string, MessageKey> = {
  busy: "kotib.problemBusy",
  no_sound: "kotib.problemNoSound",
};
export const startProblem = (code: unknown): MessageKey => START_PROBLEMS[String(code)] ?? "kotib.problemStart";

const SUMMARY_PROBLEMS: Record<string, MessageKey> = {
  plan: "kotib.summaryPlan",
  quota: "kotib.summaryQuota",
  limit: "kotib.askLimit",
  offline: "kotib.summaryOffline",
  signed_out: "kotib.summarySignedOut",
  not_ready: "kotib.summaryNotReady",
};
const ASK_PROBLEMS: Record<string, MessageKey> = {
  ...SUMMARY_PROBLEMS,
  plan: "kotib.askPlan",
  signed_out: "kotib.askSignedOut",
  not_ready: "kotib.askNoText",
};
const TRANSLATE_PROBLEMS: Record<string, MessageKey> = {
  plan: "kotib.translatePlan",
  limit: "kotib.askLimit",
  offline: "kotib.summaryOffline",
  signed_out: "kotib.summarySignedOut",
};
const RECALL_PROBLEMS: Record<string, MessageKey> = {
  ...ASK_PROBLEMS,
  plan: "kotib.allPlan",
  quota: "kotib.allQuota",
  none: "kotib.allNone",
};
const NAME_PROBLEMS: Record<string, MessageKey> = {
  plan: "kotib.namePlan",
  limit: "kotib.askLimit",
  offline: "kotib.summaryOffline",
  signed_out: "kotib.nameSignedOut",
  not_ready: "kotib.askNoText",
};
export const nameProblem = (code: unknown): MessageKey => NAME_PROBLEMS[String(code)] ?? "kotib.nameFailed";
export const askProblem = (code: unknown): MessageKey => ASK_PROBLEMS[String(code)] ?? "kotib.askFailed";
export const translateProblem = (code: unknown): MessageKey => TRANSLATE_PROBLEMS[String(code)] ?? "kotib.translateFailed";
export const recallProblem = (code: unknown): MessageKey => RECALL_PROBLEMS[String(code)] ?? "kotib.askFailed";
export const summaryProblem = (code: unknown): MessageKey => SUMMARY_PROBLEMS[String(code)] ?? "kotib.summaryFailed";

/** The whole meeting as text, for pasting somewhere. The person's own notes go first. */
export function meetingText(meeting: Pick<Meeting, "title" | "notes" | "turns" | "people" | "summary">, t: Translate): string {
  const nameOf = speakerNames(meeting, t);
  const said = blocksOf(meeting.turns).map((block) => `[${clock(Math.floor(block.startMs / 1000))}] ${nameOf(block)}: ${block.text}`);
  const parts = [meeting.title.trim(), meeting.notes.trim(), meeting.summary ? summaryText(meeting.summary, t) : "", said.join("\n")];
  return parts.filter((part) => part !== "").join("\n\n");
}

/** A number to tell texts apart by, from which nothing of them can be read back. */
export function traceOf(text: string): number {
  let trace = 0;
  for (let index = 0; index < text.length; index++) trace = (Math.imul(trace, 31) + text.charCodeAt(index)) | 0;
  return trace;
}
