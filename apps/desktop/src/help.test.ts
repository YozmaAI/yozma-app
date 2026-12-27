import { describe, expect, it } from "vitest";
import { placeIn, placeOfError } from "./faults";
import { drawnSize, encoded, startsDay } from "./help";
import { placeOf } from "./news";

describe("a picture for us", () => {
  it("is drawn whole, and no larger than it has to be to be read", () => {
    expect(drawnSize(3200, 1800)).toEqual({ width: 1600, height: 900 });
    expect(drawnSize(1080, 2400)).toEqual({ width: 720, height: 1600 });
    expect(drawnSize(400, 300)).toEqual({ width: 400, height: 300 });
    expect(drawnSize(20_000, 1)).toEqual({ width: 1600, height: 1 });
  });

  it("goes without the front of its address", () => {
    expect(encoded("data:image/jpeg;base64,AAAA")).toEqual({ base64: "AAAA", bytes: 3 });
  });
});

describe("the conversation", () => {
  it("names each day once", () => {
    const at = (day: number, hour: number) => ({ at: new Date(2026, 11, day, hour).getTime() });
    const messages = [at(26, 9), at(26, 23), at(27, 1)];
    expect(messages.map((_, index) => startsDay(messages, index))).toEqual([true, false, true]);
  });

  it("can be asked for by a link", () => {
    expect(placeOf("help")).toEqual({ dialog: "help" });
  });
});

describe("what broke", () => {
  it("is told as a place in our script, never with its message", () => {
    expect(placeIn("http://tauri.localhost/assets/index-DHwAR1_b.js", 1, 2045)).toBe("index-DHwAR1_b.js:1:2045");
    const stack = "TypeError: cannot read 'maxfiy matn' of undefined\n    at Row (http://tauri.localhost/assets/index-DHwAR1_b.js:1:2045)\n    at x (a.js:2:3)";
    expect(placeOfError(stack)).toBe("index-DHwAR1_b.js:1:2045");
    expect(placeOfError("Error: https://a.example/x?matn=maxfiy")).toBeNull();
    expect(placeOfError(undefined)).toBeNull();
  });
});
