import { describe, expect, it } from "vitest";
import { FIFTH_GEN_VIDEO, FOURTH_GEN_COLOR, FOURTH_GEN_MONO, MINI_2G, THIRD_GEN, lookFor } from "./looks";

describe("the preview iPod's look", () => {
  it("is the model's own look, and the 4G mono's for a model without one", () => {
    expect(lookFor("iPod 4th generation (mono)")).toBe(FOURTH_GEN_MONO);
    expect(lookFor("iPod photo")).toBe(FOURTH_GEN_MONO);
    expect(lookFor(undefined)).toBe(FOURTH_GEN_MONO);
  });

  it("draws the mini 2G with its 138 by 110 screen in its coloured body", () => {
    const mini = lookFor("iPod mini 2nd generation");
    expect(mini).toBe(MINI_2G);
    expect(mini.screen.width / mini.screen.height).toBeCloseTo(138 / 110, 1);
    expect(mini.body.from).not.toBe(FOURTH_GEN_MONO.body.from);
  });

  it("draws the 4G Color with its colour screen, by its model entry's name", () => {
    const color = lookFor("iPod photo and iPod with color display");
    expect(color).toBe(FOURTH_GEN_COLOR);
    expect(color.screen.width / color.screen.height).toBe(220 / 176);
  });

  it("draws the 3G in its own look", () => {
    expect(lookFor("iPod 3rd generation")).toBe(THIRD_GEN);
  });

  it("draws both Videos with a 4:3 colour screen of their own", () => {
    for (const name of ["iPod 5th generation (Video)", "iPod 5th generation (Video, late 2006)"]) {
      expect(lookFor(name)).toBe(FIFTH_GEN_VIDEO);
    }
    expect(FIFTH_GEN_VIDEO.screen.width / FIFTH_GEN_VIDEO.screen.height).toBeCloseTo(320 / 240, 1);
  });

});
