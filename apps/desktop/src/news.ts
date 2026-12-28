import type { NewsCard } from "./api";

/** The news' text comes with empty lines between its paragraphs. */
export function paragraphs(body: string): string[] {
  return body
    .split(/\n{2,}/)
    .map((part) => part.trim())
    .filter((part) => part !== "");
}

/** One tap on an answer is enough, unless something can be written beside it: then there is a button to send both. */
export const answersAtOnce = (news: Pick<NewsCard, "write">) => !news.write;

export const canSend = (chosen: string | null, text: string) => chosen !== null || text.trim() !== "";

/** Where in the Hub a name from the backend leads. */
export type HubPlace =
  | { page: "dictation" | "insights" | "dictionary" | "snippets" | "notes" | "files" | "kotib" | "transforms" }
  | { sheet: "general" | "speech" | "style" | "account" | "privacy" }
  | { dialog: "plans" | "invite" | "help" };

const PLACES: Record<string, HubPlace> = {
  dictation: { page: "dictation" },
  insights: { page: "insights" },
  dictionary: { page: "dictionary" },
  snippets: { page: "snippets" },
  notes: { page: "notes" },
  files: { page: "files" },
  kotib: { page: "kotib" },
  transforms: { page: "transforms" },
  settings: { sheet: "general" },
  speech: { sheet: "speech" },
  style: { sheet: "style" },
  account: { sheet: "account" },
  privacy: { sheet: "privacy" },
  plans: { dialog: "plans" },
  invite: { dialog: "invite" },
  help: { dialog: "help" },
};

export const HUB_PLACES = Object.keys(PLACES);

/** Null for a name this version does not know: the Hub stays where it is. */
export const placeOf = (name: string): HubPlace | null => (Object.hasOwn(PLACES, name) ? PLACES[name]! : null);
