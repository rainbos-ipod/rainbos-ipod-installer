// Development only. The pretend players and computers the mock can stand for, one per situation the screens must
// handle. Pick one with the switch at the bottom of the window, or with ?scenario= in the address.

export type Scenario =
  | "fresh-found"
  | "fresh-none"
  | "wrong-file"
  | "update"
  | "music-drift"
  | "interrupted"
  | "broken"
  | "offline"
  | "unknown"
  | "rockbox"
  | "earlier-build"
  | "unexpected-layout"
  | "unreadable"
  | "app-update"
  | "app-update-deb";

export const SCENARIOS: { id: Scenario; label: string }[] = [
  { id: "fresh-found", label: "First install, Apple's file already in Downloads" },
  { id: "fresh-none", label: "First install, no Apple file yet" },
  { id: "wrong-file", label: "Picks the wrong file first" },
  { id: "update", label: "RainbOS already installed" },
  { id: "music-drift", label: "Apple's sync wrote the music library with old file sizes" },
  { id: "interrupted", label: "Last install was interrupted" },
  { id: "broken", label: "The iPod won't start, and saved copies are on this computer" },
  { id: "offline", label: "No network the first time RainbOS is downloaded" },
  { id: "unknown", label: "An iPod we don't support" },
  { id: "rockbox", label: "Rockbox is on the iPod" },
  { id: "earlier-build", label: "The iPod has older Apple software" },
  { id: "unexpected-layout", label: "The iPod's disk isn't laid out as expected" },
  { id: "unreadable", label: "The iPod can't be read" },
  { id: "app-update", label: "A newer version of this app is out" },
  { id: "app-update-deb", label: "A newer version of this app is out, installed from the .deb" },
];

export function isScenario(s: string | null): s is Scenario {
  return SCENARIOS.some((x) => x.id === s);
}
