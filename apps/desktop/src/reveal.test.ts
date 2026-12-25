import { describe, expect, it } from "vitest";
import { pacer } from "./Reveal";

describe("pacer", () => {
  it("lets each piece begin where the one before it ended", () => {
    const pace = pacer(["bir ikki uch", "", "tort besh"]);
    const [first, none, last] = ["bir ikki uch", "", "tort besh"].map(pace);
    expect(first?.from).toBe(0);
    expect(last?.from).toBe(3 * (first?.step ?? 0));
    expect(none?.from).toBe(last?.from);
  });

  it("keeps nobody waiting for a long text", () => {
    const long = "so'z ".repeat(2_000);
    const pace = pacer([long, "oxiri"]);
    pace(long);
    expect(pace("oxiri").from).toBeLessThanOrEqual(2_400);
  });
});
