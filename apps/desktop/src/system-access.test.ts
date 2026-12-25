import { describe, expect, it } from "vitest";
import type { SystemAccess } from "./api";
import { accessProblem } from "./SystemAccess";

describe("what stands in the way on a Mac", () => {
  const fine: SystemAccess = { typing: "all", picker: false, mic: "given", misplaced: false };

  it("is nothing when all is allowed, or on another system", () => {
    expect(accessProblem(null, true)).toBeNull();
    expect(accessProblem(fine, true)).toBeNull();
    expect(accessProblem({ ...fine, mic: "not_asked" }, true), "the first dictation asks").toBeNull();
  });

  it("is said one at a time, starting with what makes the others pointless", () => {
    expect(accessProblem({ ...fine, typing: "no", mic: "blocked", misplaced: true }, true)).toBe("misplaced");
    expect(accessProblem({ ...fine, typing: "no", mic: "blocked" }, true)).toBe("mic");
    expect(accessProblem({ ...fine, typing: "no" }, true)).toBe("lost");
  });

  it("is not that the text is copied, for whoever chose that", () => {
    expect(accessProblem({ ...fine, typing: "no" }, false)).toBeNull();
  });

  it("is a permission for only some apps, whoever gave it: that is never what was meant", () => {
    for (const wanted of [true, false]) expect(accessProblem({ ...fine, typing: "chosen", picker: true }, wanted)).toBe("chosen");
  });
});
