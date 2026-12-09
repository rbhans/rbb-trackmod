<p align="center"><img src="docs/icon.png" width="128" alt="rbb-trackmod icon"></p>

# rbb-trackmod

A macOS menu bar app that turns your trackpad into widgets. Hold a hotkey and the trackpad becomes a number pad, a map of your screen, an app launcher, or a grid of buttons you build yourself. Haptic ticks let you find things by feel, so you don't have to look.

<p align="center"><img src="docs/screenshot.png" width="420" alt="rbb-trackmod window"></p>

## Widgets

- **Numpad** (default ⌃⌥): the trackpad is a 4 × 4 number pad. It ticks at the centre of each key and twice on 5, like the bump on a real number pad. Click, or lift, to type into any field in any app. It can type as number-pad keys or as number-row keys, for apps that ignore the number pad.
- **Windows** (default ⌃⌘): the trackpad is a map of your screen. One finger picks a half, a quarter or full screen; two fingers pick thirds. Lift to snap the focused window there.
- **Launcher** (default ⌥⌘): a radial dial of 16 apps in two rings, picked by the direction you slide. The inner ring crackles with electricity and the outer ring burns; lift in the middle to cancel. You choose the apps.
- **Your own:** up to six widgets you build, each a grid of up to 5 × 4 buttons. A button can press a shortcut, type text, open an app, open a link or file, or run a shell command.

<p align="center">
  <img src="docs/numpad.png" width="270" alt="Numpad overlay">
  <img src="docs/launcher.png" width="370" alt="Launcher dial">
  <img src="docs/custom.png" width="270" alt="A widget of your own">
</p>

Every hotkey can be changed: modifiers alone, or modifiers with a key. A widget can stay on while you hold its hotkey or toggle on and off. Esc always leaves. The pointer stays still while a widget has the trackpad, and clicks go to the widget, not the app underneath.

Other settings: haptic strength, an on-screen overlay of the trackpad, and a menu-bar-only mode with no Dock icon.

## Install

1. Download `rbb-trackmod-<version>.zip` from [Releases](../../releases) and unzip it.
2. Move `rbb-trackmod.app` to Applications.
3. The app isn't notarized, so the first time, right-click it and choose **Open** (or run `xattr -dr com.apple.quarantine /Applications/rbb-trackmod.app`).
4. Grant Accessibility when asked (System Settings → Privacy & Security → Accessibility). macOS needs it for an app that watches hotkeys, types, and moves windows.

Requires macOS 11 or later on Apple Silicon, with a built-in or Magic Trackpad. It reads the trackpad and plays haptics through Apple's private MultitouchSupport framework, so a future macOS update could break it.

## Build from source

```sh
./bundle.sh            # builds rbb-trackmod.app
open rbb-trackmod.app
```

Needs Rust (the toolchain is pinned in `rust-toolchain.toml`). Built with [Rune](https://github.com/anomalyco/rune), with its effects library, rune-fx, for the glows, lightning, fire and liquid metal.

Settings are saved in `~/Library/Application Support/rbb-trackmod/config.json`.

---

Part of a set of little tools by [robboborben](https://robboborben.xyz/).
