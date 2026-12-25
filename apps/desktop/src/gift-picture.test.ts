import { describe, expect, it } from "vitest";
import { nameLines } from "./gift-picture";

const fits = (text: string) => text.length <= 20;

describe("a name on the card", () => {
  it("stays on one line when it fits", () => {
    expect(nameLines("Aziza Karimova", 2, fits)).toEqual(["Aziza Karimova"]);
  });

  it("goes on to the next line at a space", () => {
    expect(nameLines("International Cooperation Dept", 2, fits)).toEqual(["International", "Cooperation Dept"]);
  });

  it("ends in an ellipsis where there is no more room, and that still fits", () => {
    const lines = nameLines("International Cooperation Department of a University", 2, fits);
    expect(lines).toEqual(["International", "Cooperation…"]);
    for (const line of lines) expect(fits(line)).toBe(true);
  });

  it("says nothing for an empty name", () => {
    expect(nameLines("  ", 2, fits)).toEqual([""]);
  });
});
