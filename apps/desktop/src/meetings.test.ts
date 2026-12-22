import { describe, expect, it } from "vitest";
import type { MeetingTurn } from "./api";
import { translator } from "./i18n";
import { blocksOf, meetingText, summaryProblem, summaryText, withTurn } from "./meetings";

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
    const text = meetingText({ title: "Reja", notes: "- narx", turns: [said("you", 0, "Salom."), said("them", 65_000, "Ha.")], summary: null }, translator("en"));
    expect(text).toBe("Reja\n\n- narx\n\n[0:00] You: Salom.\n[1:05] Them: Ha.");
  });

  it("leaves out what is empty", () => {
    expect(meetingText({ title: "", notes: " ", turns: [said("you", 0, "Salom.")], summary: null }, translator("en"))).toBe("[0:00] You: Salom.");
  });
});

describe("summaryText", () => {
  const summary = { title: "Launch", tldr: "We start on Monday.", topics: [], decisions: [{ text: "Start on Monday", startMs: 0 }], openQuestions: [] };

  it("says who and by when only as far as the meeting did, and has no empty headings", () => {
    const nextSteps = [
      { action: "Send the design", owner: "Dilnoza", due: "Friday", startMs: 0 },
      { action: "Call the client", owner: null, due: null, startMs: 0 },
    ];
    expect(summaryText({ ...summary, nextSteps }, translator("en"))).toBe(
      "We start on Monday.\n\nDecisions\n- Start on Monday\n\nNext steps\n- Send the design (Dilnoza, Friday)\n- Call the client",
    );
  });
});

describe("summaryProblem", () => {
  it("has words for what the app says, and for anything else", () => {
    expect(summaryProblem("quota")).toBe("kotib.summaryQuota");
    expect(summaryProblem(new Error("x"))).toBe("kotib.summaryFailed");
  });
});
