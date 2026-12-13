The RainbOS iPod Installer {{version}} for {{platforms}}. It installs [RainbOS](https://github.com/rainbos-ipod/rainbos-4g),
patched-stock firmware for the iPod 4th generation with a monochrome screen, and the extensions you pick.
{{#windows}}

The Windows build is a beta. We haven't tested it on many machines yet, so it may not work on yours. If something
goes wrong, or if it works well, please tell us in a
[GitHub issue](https://github.com/rainbos-ipod/rainbos-ipod-installer/issues) and say which version of Windows you use.
{{/windows}}
{{#release-only}}

The Windows build of this version is a beta, in the separate prerelease
[{{betaTag}}](https://github.com/rainbos-ipod/rainbos-ipod-installer/releases/tag/{{betaTag}}).
{{/release-only}}

## Download

{{#mac}}
- **{{dmg}}**: open it and drag RainbOS iPod Installer into Applications.
- **{{zip}}**: the same app, zipped, if you'd rather not use a disk image.

Both run on Apple silicon and Intel Macs.
{{/mac}}
{{#linux}}

- **{{appimage}}**: for any x86_64 Linux. Run `chmod +x {{appimage}}` once, then open it.
- **{{deb}}**: for Debian, Ubuntu and their relatives on x86_64. Install it with `sudo apt install ./{{deb}}`. It
  doesn't update itself: when a new version is out, the app links to the new .deb.
{{/linux}}
{{#windows}}

- **{{msi}}**: for Windows 10 or later on x86_64. It isn't signed yet, so SmartScreen stops it the first time: click
  **More info**, then **Run anyway**.
{{/windows}}

The app downloads the newest RainbOS firmware release and the extensions catalog from GitHub when you reach the
features step, so it needs an internet connection. It never ships Apple's firmware: download `iPod_4.3.1.1.ipsw`
from Apple as the [README](https://github.com/rainbos-ipod/rainbos-ipod-installer#readme) explains, and the app
finds it in your Downloads folder.
{{#mac-unsigned}}

## Opening the app on a Mac

This app is not signed or notarised by Apple yet, so macOS refuses to open it the first time and says Apple could
not check it for malicious software. To open it:

1. Open RainbOS iPod Installer from Applications. macOS refuses it; click **Done**.
2. Open **System Settings**, choose **Privacy & Security**, and scroll down to Security. It names RainbOS iPod
   Installer with an **Open Anyway** button; the button appears for about an hour after step 1.
3. Click **Open Anyway**, then **Open Anyway** again in the dialog, and enter your Mac's password if asked.

From then on it opens like any other app. This is the only way on macOS 15 Sequoia and later: Control-clicking
the app and choosing Open no longer gets past the warning. On macOS 14 Sonoma and earlier, Control-click the app
in Applications, choose **Open**, then **Open** again.

If you prefer Terminal, this clears the download's quarantine flag so the app opens directly:

```sh
xattr -dr com.apple.quarantine "/Applications/RainbOS iPod Installer.app"
```
{{/mac-unsigned}}
