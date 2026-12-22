import { describe, expect, it } from "vitest";
import type { MeetingTurn } from "./api";
import { translator } from "./i18n";
import { blocksOf, meetingText, withTurn } from "./meetings";

const said = (side: MeetingTurn["side"], startMs: number, text: string): MeetingTurn => ({ side, startMs, text });

describe("withTurn", () => {
  it("puts a sentence where it was said, not where it was heard", () => {
    const turns = [said("them", 0, "a"), said("them", 9000, "c")];
    expect(withTurn(turns, said("you", 4000, "b")).map((turn) => turn.text)).toEqual(["a", "b", "c"]);
    expect(withTurn([], said("you", 4000, "b"))).toHaveLength(1);
    expect(withTurn(turns, said("you", 9000, "d")).map((turn) => turn.text)).toEqual(["a", "c", "d"]);
  });
});

describe("blocksOf", () => {
  it("puts one side's sentences in a row together, until the other speaks or a minute goes by", () => {
    const blocks = blocksOf([said("you", 0, "Salom."), said("you", 3000, "Eshityapsizmi?"), said("them", 5000, "Ha."), said("them", 70_000, "Boshladik.")]);
    expect(blocks.map((block) => block.text)).toEqual(["Salom. Eshityapsizmi?", "Ha.", "Boshladik."]);
    expect(blocks[2]?.startMs).toBe(70_000);
  });
});

describe("meetingText", () => {
  it("has the title, the notes and who said what when", () => {
    const text = meetingText({ title: "Reja", notes: "- narx", turns: [said("you", 0, "Salom."), said("them", 65_000, "Ha.")] }, translator("en"));
    expect(text).toBe("Reja\n\n- narx\n\n[0:00] You: Salom.\n[1:05] Them: Ha.");
  });

  it("leaves out what is empty", () => {
    expect(meetingText({ title: "", notes: " ", turns: [said("you", 0, "Salom.")] }, translator("en"))).toBe("[0:00] You: Salom.");
  });
});
