// How the preview iPod is drawn for each model: its body, its screen's size and place, and its click wheel. A model
// adds its own look here under the model entry's name; any model without one is drawn as the 4G mono. Sizes are in
// the drawing's units, a body 200 wide and 330 tall, which the window scales.

export type IpodLook = {
  /** The front's shading, top to bottom, and its edge. */
  body: { from: string; to: string; edge: string };
  /** The display and the frame around it: from the body's top, and its size, in the display's proportions. */
  screen: { top: number; width: number; height: number; frame: number; lcd: string; ink: string; fontSize: number };
  /** The click wheel and its centre button, the wheel's distance from the body's bottom, and its printed labels. */
  wheel: { size: number; centre: number; bottom: number; face: string; edge: string; labels: string; button: string };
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

const LOOKS: Record<string, IpodLook> = {
  "iPod 4th generation (mono)": FOURTH_GEN_MONO,
};

/** The look for a model, by the model entry's name, or the 4G mono's. */
export function lookFor(model: string | undefined): IpodLook {
  return (model && LOOKS[model]) || FOURTH_GEN_MONO;
}
