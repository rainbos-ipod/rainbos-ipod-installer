// How the preview iPod is drawn for each model: its body, its screen's size and place, and its click wheel. A model
// adds its own look here under the model entry's name; any model without one is drawn as the 4G mono. Sizes are in
// the drawing's units, a body 200 wide and 330 tall, which the window scales.

export type IpodLook = {
  /** The front's shading, top to bottom, and its edge. */
  body: { from: string; to: string; edge: string };
  /** The display and the frame around it: from the body's top, and its size, in the display's proportions. */
  screen: {
    top: number;
    width: number;
    height: number;
    frame: number;
    lcd: string;
    ink: string;
    fontSize: number;
    /** The selected row's background, where it isn't the ink, as on a colour screen. */
    highlight?: string;
  };
  /** The click wheel and its centre button, the wheel's distance from the body's bottom, and its printed labels. */
  wheel: { size: number; centre: number; bottom: number; face: string; edge: string; labels: string; button: string };
  /**
   * A row of four buttons between the display and the wheel, from the body's top, each `size` across, lit in
   * `light`; a model with them prints no labels on its wheel.
   */
  buttons?: { top: number; size: number; face: string; edge: string; light: string };
};

/**
 * The iPod 4th generation with the black-and-white screen: a white polycarbonate front, a 2-inch 160 by 128
 * display high on the body, and a light grey click wheel with MENU and the skip and play marks printed in white, around a
 * white centre button.
 */
export const FOURTH_GEN_MONO: IpodLook = {
  body: { from: "#ffffff", to: "#f7f7f8", edge: "#d4d4d8" },
  screen: { top: 22, width: 130, height: 104, frame: 4, lcd: "#c9d3c1", ink: "#18181b", fontSize: 9 },
  wheel: { size: 132, centre: 46, bottom: 30, face: "#d6d7da", edge: "#c4c5c9", labels: "#ffffff", button: "#ffffff" },
};

/**
 * The iPod mini 2nd generation: an anodised aluminium body, drawn in its blue, a 1.67-inch 138 by 110 display in
 * four shades of grey, and a grey click wheel whose labels and centre button take the body's colour. Its screen
 * holds fewer pixels than the 4G's in nearly the same width, so the type is larger.
 */
export const MINI_2G: IpodLook = {
  body: { from: "#8fb8e0", to: "#6f9fcf", edge: "#5a87b5" },
  screen: { top: 30, width: 128, height: 102, frame: 4, lcd: "#c4cbcc", ink: "#2b2f33", fontSize: 10 },
  wheel: { size: 124, centre: 44, bottom: 32, face: "#e2e4e7", edge: "#c9ccd1", labels: "#6f9fcf", button: "#d6d9dd" },
};

/**
 * The iPod photo and the iPod with color display: the 4th generation's white front and white click wheel with grey
 * labels, and a 220 by 176 colour display, the same proportions as the mono's, drawn white with black text and the
 * selected row in blue.
 */
export const FOURTH_GEN_COLOR: IpodLook = {
  body: { from: "#ffffff", to: "#f4f4f5", edge: "#d4d4d8" },
  screen: { top: 22, width: 130, height: 104, frame: 4, lcd: "#ffffff", ink: "#111111", fontSize: 8.5, highlight: "#2f6fd6" },
  wheel: { size: 132, centre: 46, bottom: 30, face: "#f7f7f8", edge: "#d4d4d8", labels: "#a1a1aa", button: "#ffffff" },
};

/**
 * The iPod 3rd generation: a white front with the same 2-inch 160 by 128 display, a touch wheel with nothing
 * printed on it around a centre button, and four round buttons in a row between them, back, MENU, play and pause,
 * forward, with red-orange backlit labels.
 */
export const THIRD_GEN: IpodLook = {
  body: { from: "#ffffff", to: "#f4f4f5", edge: "#d4d4d8" },
  screen: { top: 22, width: 130, height: 104, frame: 4, lcd: "#c9d3c1", ink: "#18181b", fontSize: 9 },
  wheel: { size: 118, centre: 40, bottom: 22, face: "#e4e4e7", edge: "#c4c5c9", labels: "#e4e4e7", button: "#ffffff" },
  buttons: { top: 150, size: 26, face: "#f4f4f5", edge: "#c4c5c9", light: "#f05a28" },
};

/**
 * The iPod 5th generation (Video), 5G and 5.5G alike: a white front, a 2.5-inch 320 by 240 colour display, 4:3 and
 * wider than the 4G's, with a white menu, dark text and the selected row in blue, and a white click wheel with grey labels close to the bottom.
 */
export const FIFTH_GEN_VIDEO: IpodLook = {
  body: { from: "#ffffff", to: "#f4f4f5", edge: "#d4d4d8" },
  screen: { top: 18, width: 152, height: 114, frame: 3, lcd: "#fbfcfe", ink: "#1f2a44", fontSize: 9, highlight: "#3b78d8" },
  wheel: { size: 120, centre: 44, bottom: 24, face: "#f7f7f8", edge: "#d4d4d8", labels: "#a1a1aa", button: "#ffffff" },
};

const LOOKS: Record<string, IpodLook> = {
  "iPod 4th generation (mono)": FOURTH_GEN_MONO,
  "iPod mini 2nd generation": MINI_2G,
  "iPod photo and iPod with color display": FOURTH_GEN_COLOR,
  "iPod 3rd generation": THIRD_GEN,
  "iPod 5th generation (Video)": FIFTH_GEN_VIDEO,
  "iPod 5th generation (Video, late 2006)": FIFTH_GEN_VIDEO,
};

/** The look for a model, by the model entry's name, or the 4G mono's. */
export function lookFor(model: string | undefined): IpodLook {
  return (model && LOOKS[model]) || FOURTH_GEN_MONO;
}
