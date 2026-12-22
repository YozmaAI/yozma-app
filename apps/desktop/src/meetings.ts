import type { MeetingTurn } from "./api";
import { clock } from "./files";
import type { Translate } from "./i18n";

/** Sentences of one side in a row, shown under one name. */
export interface SpokenBlock {
  side: MeetingTurn["side"];
  startMs: number;
  text: string;
}

/** After this long a quiet, the same side's words start anew, with their own time. */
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
    if (last && last.side === turn.side && turn.startMs - last.startMs < NEW_BLOCK_MS) last.text += ` ${turn.text}`;
    else blocks.push({ side: turn.side, startMs: turn.startMs, text: turn.text });
  }
  return blocks;
}

export const sideName = (side: MeetingTurn["side"], t: Translate) => t(side === "you" ? "kotib.you" : "kotib.them");

/** The whole meeting as text, for pasting somewhere. The person's own notes go first. */
export function meetingText(meeting: { title: string; notes: string; turns: readonly MeetingTurn[] }, t: Translate): string {
  const said = blocksOf(meeting.turns).map((block) => `[${clock(Math.floor(block.startMs / 1000))}] ${sideName(block.side, t)}: ${block.text}`);
  const parts = [meeting.title.trim(), meeting.notes.trim(), said.join("\n")];
  return parts.filter((part) => part !== "").join("\n\n");
}
