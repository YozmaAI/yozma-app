import { describe, expect, it } from "vitest";
import { accessProblem } from "./SystemAccess";

describe("what stands in the way on a Mac", () => {
  const fine = { typing: true, mic: "given", misplaced: false } as const;

  it("is nothing when all is allowed, or on another system", () => {
    expect(accessProblem(null)).toBeNull();
    expect(accessProblem(fine)).toBeNull();
    expect(accessProblem({ ...fine, mic: "not_asked" }), "the first dictation asks").toBeNull();
  });

  it("is said one at a time, starting with what makes the others pointless", () => {
    expect(accessProblem({ typing: false, mic: "blocked", misplaced: true })).toBe("misplaced");
    expect(accessProblem({ typing: false, mic: "blocked", misplaced: false })).toBe("mic");
    expect(accessProblem({ ...fine, typing: false })).toBe("typing");
  });
});
