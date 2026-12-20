import { FILE_EXTENSIONS, type FileFail } from "./api";
import type { MessageKey, Translate } from "./i18n";

/** 75 → "1:15", 3725 → "1:02:05": how far into a file the reading is. */
export function clock(seconds: number): string {
  const whole = Math.max(0, Math.floor(seconds));
  const hours = Math.floor(whole / 3600);
  const minutes = Math.floor((whole % 3600) / 60);
  const rest = String(whole % 60).padStart(2, "0");
  return hours > 0 ? `${hours}:${String(minutes).padStart(2, "0")}:${rest}` : `${minutes}:${rest}`;
}

/** Whole minutes, rounded up, so a few seconds left never reads as none. */
export function minutes(seconds: number): number {
  return Math.ceil(Math.max(0, seconds) / 60);
}

/** The extension the computer goes by, or "" for a name without one it can read. */
export function extensionOf(name: string): string {
  const dot = name.lastIndexOf(".");
  const extension = dot < 0 ? "" : name.slice(dot + 1).toLowerCase();
  return (FILE_EXTENSIONS as readonly string[]).includes(extension) ? extension : "";
}

/** The first of the dropped paths Yozma reads, so a document dropped by mistake changes nothing. */
export function firstAudioPath(paths: readonly string[]): string | null {
  return paths.find((path) => extensionOf(path.split(/[\\/]/).pop() ?? "") !== "") ?? null;
}

/** A file on its way to the Files page. A new one gets the next number, even when it is the same file again. */
export interface IncomingFile {
  path: string;
  id: number;
}

export function nextIncoming(old: IncomingFile | null, path: string): IncomingFile {
  return { path, id: (old?.id ?? 0) + 1 };
}

const MESSAGES: Record<Exclude<FileFail["code"], "too_long" | "cancelled">, MessageKey> = {
  plan: "files.locked",
  quota: "files.err.quota",
  unsupported: "files.err.unsupported",
  broken: "files.err.broken",
  empty: "files.err.empty",
  offline: "files.err.offline",
  signed_out: "files.err.signedOut",
  busy: "files.err.busy",
  failed: "files.err.failed",
};

/** What to say when a file did not become text. A stop the person asked for says nothing. */
export function failMessage(fail: FileFail, t: Translate): string | null {
  if (fail.code === "cancelled") return null;
  if (fail.code === "too_long") return t("files.err.tooLong", { minutes: minutes(fail.seconds), left: Math.floor(fail.left / 60) });
  return t(MESSAGES[fail.code] ?? "files.err.failed");
}

/** A reply from the app that is not one of ours, such as a thrown error, counts as failed. */
export function asFail(error: unknown): FileFail {
  if (error && typeof error === "object" && "code" in error && typeof (error as FileFail).code === "string") {
    const fail = error as FileFail;
    return { code: fail.code, text: fail.text ?? "", seconds: fail.seconds ?? 0, left: fail.left ?? 0 };
  }
  return { code: "failed", text: "", seconds: 0, left: 0 };
}

/** What the Files page's history calls a file: its own name, or "Voice message" when it had none. */
export function fileTitle(name: string, t: Translate): string {
  return name.trim() || t("files.untitled");
}

/** Whether a kept file fits what was typed in the search: its name or its text, any case. */
export function fileMatches(item: { name: string; text: string }, query: string): boolean {
  const wanted = query.trim().toLocaleLowerCase();
  return wanted === "" || item.name.toLocaleLowerCase().includes(wanted) || item.text.toLocaleLowerCase().includes(wanted);
}

/** The .txt a kept file's text is saved as: its name without the extension, or the day it was made. */
export function textFileName(item: { name: string; createdAt: number }): string {
  const dot = item.name.lastIndexOf(".");
  const stem = (dot > 0 ? item.name.slice(0, dot) : item.name).trim();
  if (stem) return stem;
  const day = new Date(item.createdAt);
  const pad = (value: number) => String(value).padStart(2, "0");
  return `Yozma ${day.getFullYear()}-${pad(day.getMonth() + 1)}-${pad(day.getDate())}`;
}
