import type { HelpMessage, HelpPicture } from "./api";

export const LONGEST_MESSAGE = 4000;
/** Less than the app takes, so that a picture made here is never turned away. */
const LARGEST_PICTURE = 380 * 1024;
const LONGEST_SIDE = 1600;

/** How large a picture is drawn: whole, and no longer than a screen needs to be read. */
export function drawnSize(width: number, height: number): { width: number; height: number } {
  const share = Math.min(1, LONGEST_SIDE / Math.max(width, height, 1));
  return { width: Math.max(1, Math.round(width * share)), height: Math.max(1, Math.round(height * share)) };
}

/** What is after the comma of a `data:` address, and how many bytes that is. */
export function encoded(address: string): { base64: string; bytes: number } {
  const base64 = address.slice(address.indexOf(",") + 1);
  return { base64, bytes: Math.floor((base64.length * 3) / 4) };
}

/** Whatever was picked, dropped or pasted, made small enough to send. Null if it is no picture. */
export async function readPicture(file: Blob): Promise<(HelpPicture & { address: string }) | null> {
  try {
    const picture = await createImageBitmap(file);
    const size = drawnSize(picture.width, picture.height);
    const canvas = document.createElement("canvas");
    canvas.width = size.width;
    canvas.height = size.height;
    const pen = canvas.getContext("2d");
    if (!pen) return null;
    // A picture with nothing behind it would turn black as a JPEG.
    pen.fillStyle = "#fff";
    pen.fillRect(0, 0, size.width, size.height);
    pen.drawImage(picture, 0, 0, size.width, size.height);
    picture.close();
    for (const quality of [0.86, 0.7, 0.5, 0.3]) {
      const address = canvas.toDataURL("image/jpeg", quality);
      const { base64, bytes } = encoded(address);
      if (bytes <= LARGEST_PICTURE) return { kind: "image/jpeg", base64, address };
    }
    return null;
  } catch {
    return null;
  }
}

/** The day is written once, above the first message of it. */
export function startsDay(messages: Pick<HelpMessage, "at">[], index: number): boolean {
  const day = (at: number) => new Date(at).toDateString();
  return index === 0 || day(messages[index - 1]!.at) !== day(messages[index]!.at);
}
