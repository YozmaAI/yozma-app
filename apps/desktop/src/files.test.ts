import { describe, expect, it } from "vitest";
import { asFail, clock, extensionOf, failMessage, fileMatches, fileTitle, firstAudioPath, minutes, nextIncoming, textFileName } from "./files";
import { translator } from "./i18n";

const t = translator("en");

describe("files", () => {
  it("shows how far the reading is like a player does", () => {
    expect(clock(0)).toBe("0:00");
    expect(clock(75)).toBe("1:15");
    expect(clock(3725)).toBe("1:02:05");
  });

  it("rounds minutes up, so a few seconds never read as none", () => {
    expect(minutes(1)).toBe(1);
    expect(minutes(120)).toBe(2);
    expect(minutes(121)).toBe(3);
  });

  it("knows the extensions the computer reads, whatever their case", () => {
    expect(extensionOf("audio_2026-12-18.OGG")).toBe("ogg");
    expect(extensionOf("Meeting.m4a")).toBe("m4a");
    expect(extensionOf("notes.txt")).toBe("");
    expect(extensionOf("no-dot")).toBe("");
  });

  it("takes the first audio file dropped, wherever it was dropped from", () => {
    expect(firstAudioPath(["C:\\Users\\a\\Downloads\\report.pdf", "C:\\Users\\a\\Downloads\\Telegram Desktop\\audio_1.ogg"])).toBe(
      "C:\\Users\\a\\Downloads\\Telegram Desktop\\audio_1.ogg",
    );
    expect(firstAudioPath(["/Users/a/Downloads/voice.OPUS"])).toBe("/Users/a/Downloads/voice.OPUS");
    expect(firstAudioPath(["/Users/a/Desktop/notes.txt", "/Users/a/folder.ogg/readme"])).toBeNull();
    expect(firstAudioPath([])).toBeNull();
  });

  it("numbers each file handed over, so the same file opened twice goes to text twice", () => {
    const first = nextIncoming(null, "/a/voice.ogg");
    const again = nextIncoming(first, "/a/voice.ogg");
    expect(first.id).toBe(1);
    expect(again).toEqual({ path: "/a/voice.ogg", id: 2 });
  });

  it("says nothing about a stop the person asked for", () => {
    expect(failMessage({ code: "cancelled", text: "so far", seconds: 0, left: 0 }, t)).toBeNull();
  });

  it("says how long the file is and how much is left", () => {
    expect(failMessage({ code: "too_long", text: "", seconds: 3601, left: 1800 }, t)).toBe(
      "The file is 61 min, and 30 min are left this month.",
    );
  });

  it("turns anything unexpected into a plain failure", () => {
    expect(asFail(new Error("boom")).code).toBe("failed");
    expect(asFail({ code: "plan", text: "" }).code).toBe("plan");
  });

  it("names a kept file by its own name, or as a voice message when it had none", () => {
    expect(fileTitle("ovozli xabar.ogg", t)).toBe("ovozli xabar.ogg");
    expect(fileTitle("  ", t)).toBe("Voice message");
  });

  it("finds a kept file by its name or its text, whatever the case", () => {
    const item = { name: "Majlis.m4a", text: "Bugungi uçraşuvda Narxlar körildi" };
    expect(fileMatches(item, "")).toBe(true);
    expect(fileMatches(item, "majlis")).toBe(true);
    expect(fileMatches(item, "narxlar")).toBe(true);
    expect(fileMatches(item, "  UÇRAŞUV ")).toBe(true);
    expect(fileMatches(item, "reklama")).toBe(false);
  });

  it("saves a kept file's text under the file's name, or the day it was made", () => {
    expect(textFileName({ name: "ovozli xabar.ogg", createdAt: 0 })).toBe("ovozli xabar");
    expect(textFileName({ name: ".ogg", createdAt: new Date(2026, 11, 19, 10).getTime() })).toBe(".ogg");
    expect(textFileName({ name: "", createdAt: new Date(2026, 11, 19, 10).getTime() })).toBe("Yozma 2026-12-19");
  });
});
