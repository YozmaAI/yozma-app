import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { NewsCard } from "./api";
import { LocaleContext } from "./i18n";
import { HUB_PLACES, answersAtOnce, canSend, paragraphs, placeOf } from "./news";
import { News } from "./NewsWindow";
import { EVERY_STEP, usedName } from "./setup-flow";

const news: NewsCard = { id: "n", kind: "news", look: "green", over: null, title: "Matn *özi* tuzaladi", body: "Bir\n\nikki", picture: false, buttons: [], options: [], write: false };
const drawn = (part: Partial<NewsCard>) =>
  renderToStaticMarkup(
    <LocaleContext.Provider value="uz-Latn">
      <News news={{ ...news, ...part }} />
    </LocaleContext.Provider>,
  );
const count = (page: string, what: RegExp) => [...page.matchAll(what)].length;

describe("news in its window", () => {
  it("has its words, the accent in italics and a paragraph for each part", () => {
    const page = drawn({ over: "Yangilik", look: "clay" });
    expect(page).toContain("<h1>Matn <em>özi</em> tuzaladi</h1>");
    expect(page).toContain("<p>Bir</p><p>ikki</p>");
    expect(page).toContain("Yangilik");
    expect(page).toContain("news-window look-clay");
  });

  it("can always be closed with a button of its own, even when none came", () => {
    expect(drawn({})).toContain("Tuşunarli");
    const page = drawn({ buttons: [{ id: "a", label: "Köriş", action: "page", target: "kotib" }, { id: "b", label: "Keyin", action: "close", target: null }] });
    expect(page).not.toContain("Tuşunarli");
    expect(page).toMatch(/btn solid">Köriş.*btn soft">Keyin/);
  });

  it("never takes the keyboard: it came up unasked", () => {
    expect(drawn({ kind: "question", write: true, options: [] }).toLowerCase()).not.toContain("autofocus");
  });
});

describe("a question", () => {
  const options = [{ id: "1", label: "Ha" }, { id: "2", label: "Yöq" }];

  it("is answered with one tap when there is nothing to write", () => {
    const page = drawn({ kind: "question", options });
    expect(count(page, /news-option"/g)).toBe(2);
    expect(page).not.toContain("<textarea");
    expect(page).not.toContain("Yuboriş");
    expect(answersAtOnce({ write: false })).toBe(true);
  });

  it("with room to write is sent with a button, once there is an answer", () => {
    const page = drawn({ kind: "question", options, write: true });
    expect(page).toContain("<textarea");
    expect(page).toMatch(/<button[^>]*disabled=""[^>]*>Yuboriş/);
    expect(answersAtOnce({ write: true })).toBe(false);
    expect([canSend(null, "  "), canSend(null, " zör "), canSend("1", "")]).toEqual([false, true, true]);
  });
});

describe("what the news leads to", () => {
  it("keeps only parts that say something", () => {
    expect(paragraphs("Bir\nqator\n\n\n ikki \n\n")).toEqual(["Bir\nqator", "ikki"]);
    expect(paragraphs("")).toEqual([]);
  });

  it("is a place the Hub has, and nothing for a name it does not know", () => {
    expect(placeOf("kotib")).toEqual({ page: "kotib" });
    expect(placeOf("plans")).toEqual({ dialog: "plans" });
    expect(placeOf("account")).toEqual({ sheet: "account" });
    for (const name of ["", "agents", "constructor", "Kotib"]) expect(placeOf(name)).toBeNull();
    expect(HUB_PLACES).toEqual(expect.arrayContaining(["kotib", "account", "plans", "insights", "dictionary", "snippets", "transforms", "notes", "files", "settings", "invite"]));
  });
});

describe("the setup's steps in the numbers of use", () => {
  it("have names the backend takes", () => {
    expect(usedName("signIn")).toBe("setup.sign_in");
    for (const step of EVERY_STEP) expect(usedName(step)).toMatch(/^[a-z0-9_.]{2,40}$/);
  });
});
