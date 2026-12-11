// The computer the app runs on, and the words that name it and its apps in the captions, so a Linux or Windows
// window never sends the person to the Mac's Finder.

export type System = "mac" | "linux" | "windows";

export type Words = {
  /** The system by name, such as "macOS". */
  system: string;
  /** What "this …" calls the computer: "Mac" on a Mac, otherwise "computer". */
  computer: string;
  /** Who asks before the iPod is read or written. Linux asks through udisks only when the person can't open the
   * disk themselves, as they can when they are in the disk group. */
  asksPermission: string;
  /** Where Apple's software on an iPod is updated and restored. */
  appleApp: string;
  /** Whether `appleApp` runs here and may offer to restore an iPod that is plugged in. */
  offersRestore: boolean;
  /** Apple's restore as the last resort, in the warning before a write. */
  lastResort: string;
  /** Where the person ejects an iPod and deletes files. */
  fileManager: string;
  /** Where the backups are kept, until the back end names the folder. */
  stateFolder: string;
  /** What to do about Apple's sync writing the music library. */
  syncNotice: string;
};

const AUTO_SYNC = '"Automatically sync when this iPod is connected"';

const WORDS: Record<System, Words> = {
  mac: {
    system: "macOS",
    computer: "Mac",
    asksPermission: "macOS asks for your password first",
    appleApp: "Finder",
    offersRestore: true,
    lastResort: "Apple's restore in Finder is the last resort. It erases your music, and it may not work for this iPod on a current Mac.",
    fileManager: "Finder",
    stateFolder: "in Application Support on this Mac",
    syncNotice: `Finder's sync wrote this library after RainbOS was installed. To stop it happening again, turn off ${AUTO_SYNC} in Finder.`,
  },
  linux: {
    system: "Linux",
    computer: "computer",
    asksPermission: "Linux may ask for your password first",
    appleApp: "iTunes or Apple Devices on Windows",
    offersRestore: false,
    lastResort: "Apple's restore, in iTunes or Apple Devices on Windows, is the last resort. It erases your music.",
    fileManager: "your file manager",
    stateFolder: "in your data folder on this computer",
    syncNotice: `Apple's sync wrote this library after RainbOS was installed. To stop it happening again, turn off ${AUTO_SYNC} wherever you sync it.`,
  },
  windows: {
    system: "Windows",
    computer: "computer",
    asksPermission: "Windows asks for administrator permission first",
    appleApp: "iTunes or Apple Devices",
    offersRestore: true,
    lastResort: "Apple's restore in iTunes or Apple Devices is the last resort. It erases your music.",
    fileManager: "File Explorer",
    stateFolder: "in your AppData folder on this computer",
    syncNotice: `Apple's sync wrote this library after RainbOS was installed. To stop it happening again, turn off ${AUTO_SYNC} in iTunes or Apple Devices.`,
  },
};

/** The system a web view's user agent names. Anything that names neither Windows nor Linux is taken for a Mac. */
export function systemOf(userAgent: string): System {
  if (/Windows/.test(userAgent)) return "windows";
  if (/Linux|X11/.test(userAgent)) return "linux";
  return "mac";
}

export const wordsFor = (system: System): Words => WORDS[system];

/** The words for the computer the app runs on now. */
export const HERE: Words = wordsFor(systemOf(typeof navigator === "undefined" ? "" : navigator.userAgent));
