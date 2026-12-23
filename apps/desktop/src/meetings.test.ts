import { describe, expect, it } from "vitest";
import type { MeetingTurn } from "./api";
import { translator } from "./i18n";
import { blocksOf, meetingText, speakerNames, summaryProblem, summaryText, withMerged, withName, withTurn } from "./meetings";

const said = (side: MeetingTurn["side"], startMs: number, text: string, person?: number): MeetingTurn => ({ side, startMs, text, person });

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

  it("starts anew when another of the others speaks, or it is not known who", () => {
    const blocks = blocksOf([said("them", 0, "a", 1), said("them", 2000, "b", 1), said("them", 4000, "c", 2), said("them", 6000, "d"), said("them", 8000, "e", 2)]);
    expect(blocks.map(({ person, text }) => [person, text])).toEqual([
      [1, "a b"],
      [2, "c"],
      [null, "d"],
      [2, "e"],
    ]);
  });
});

describe("speakerNames", () => {
  const t = translator("uz-Latn");
  const names = (turns: MeetingTurn[], people: { person: number; name: string }[] = []) => turns.map(speakerNames({ turns, people }, t));

  it("numbers the others when there are several, and uses the names given", () => {
    const turns = [said("you", 0, "a"), said("them", 1000, "b", 1), said("them", 2000, "c", 2), said("them", 3000, "d")];
    expect(names(turns)).toEqual(["Siz", "1-suhbatdoş", "2-suhbatdoş", "Ular"]);
    expect(names(turns, [{ person: 2, name: "Zarina" }])).toEqual(["Siz", "1-suhbatdoş", "Zarina", "Ular"]);
  });

  it("has no number for the only one, but does have their name", () => {
    expect(names([said("them", 0, "a")])).toEqual(["Ular"]);
    expect(names([said("them", 0, "a", 1), said("them", 1000, "b")])).toEqual(["Ular", "Ular"]);
    expect(names([said("them", 0, "a", 1)], [{ person: 1, name: "Zarina" }])).toEqual(["Zarina"]);
  });
});

describe("withName and withMerged", () => {
  const people = [
    { person: 1, name: "Zarina" },
    { person: 3, name: "Aziz" },
  ];

  it("name, rename and take a name away", () => {
    expect(withName(people, 2, "Olim").map((one) => one.name)).toEqual(["Zarina", "Olim", "Aziz"]);
    expect(withName(people, 1, "Zara")[0]).toEqual({ person: 1, name: "Zara" });
    expect(withName(people, 1, "")).toEqual([{ person: 3, name: "Aziz" }]);
  });

  it("give one's words to the other, who keeps their name", () => {
    const turns = [said("them", 0, "a", 1), said("you", 1000, "b"), said("them", 2000, "c", 3)];
    const merged = withMerged({ turns, people }, 3, 1);
    expect(merged.turns.map((turn) => turn.person)).toEqual([1, undefined, 1]);
    expect(merged.people).toEqual([{ person: 1, name: "Zarina" }]);
  });
});

describe("meetingText", () => {
  it("has the title, the notes and who said what when", () => {
    const text = meetingText({ title: "Reja", notes: "- narx", turns: [said("you", 0, "Salom."), said("them", 65_000, "Ha.")], people: [], summary: null }, translator("en"));
    expect(text).toBe("Reja\n\n- narx\n\n[0:00] You: Salom.\n[1:05] Them: Ha.");
  });

  it("calls the others what the page calls them", () => {
    const turns = [said("them", 0, "Salom.", 1), said("them", 2000, "Ha.", 2)];
    const text = meetingText({ title: "", notes: "", turns, people: [{ person: 1, name: "Zarina" }], summary: null }, translator("en"));
    expect(text).toBe("[0:00] Zarina: Salom.\n[0:02] Speaker 2: Ha.");
  });

  it("leaves out what is empty", () => {
    expect(meetingText({ title: "", notes: " ", turns: [said("you", 0, "Salom.")], people: [], summary: null }, translator("en"))).toBe("[0:00] You: Salom.");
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
