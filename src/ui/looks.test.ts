import { describe, expect, it } from "vitest";
import { FOURTH_GEN_MONO, lookFor } from "./looks";

describe("the preview iPod's look", () => {
  it("is the model's own look, and the 4G mono's for a model without one", () => {
    expect(lookFor("iPod 4th generation (mono)")).toBe(FOURTH_GEN_MONO);
    expect(lookFor("iPod photo")).toBe(FOURTH_GEN_MONO);
    expect(lookFor(undefined)).toBe(FOURTH_GEN_MONO);
  });

});
