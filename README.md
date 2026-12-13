# Viewport

Viewport opens one website in many device sizes at once, each in a real Chromium page you
can click, type into and scroll on its own. AI coding agents such as Claude Code and Claude
Desktop can drive it over MCP: take screenshots of every device, inspect the DOM and
computed styles, find responsive problems, and check the result after they change your code.

- Real browser engine: Chromium 158 through CEF, embedded natively. No iframes, no screenshots
  standing in for the page.
- Independent viewports: each has its own cookies, storage, history and scroll. Clicking in
  the phone does not click on the desktop.
- 272 device presets: iPhones from SE to 17, Galaxy, Pixel, Xiaomi, POCO, OPPO, vivo, OnePlus, Motorola, Sony, Huawei, iPads,
  Android tablets, small/standard/large laptops, Chromebooks, Full HD to 5K and ultrawide
  monitors. Specs we could not verify are labelled *estimated*. Add your own devices, import
  and export them as JSON.
- Visual scale is separate from the CSS viewport: a 1920×1080 desktop shown at 35% still lays
  out at 1920 CSS px. Touch devices get real `(pointer: coarse)`, `(hover: none)`, touch events
  and their user agent from the first page load.
- A breakpoint ruler under every device shows where 480/640/768/1024/1280/1536px fall. Click a
  device's size to try any width, rotate, minimize (pauses rendering) or maximize it, and drag
  headers to reorder.
- Sync navigation, reload, back/forward, scroll position and orientation across devices, each
  switch on its own. Clicks and typing always stay independent.
- Inspector: device details, an element picker with box model and computed styles (and the same
  element compared across every device), console, network, a responsive issue scan with
  evidence and history, and a live log of what your AI agent is doing.
- Compare: save a baseline, change your code, then see before/after side by side, as an overlay
  slider, or as a pixel diff, per device.
- RAM and CPU of all Chromium processes in the footer, a configurable viewport limit, and
  automatic recovery when a page crashes.
- 39 MCP tools, from `get_screenshot_grid` to `run_responsive_test` and `compare_screenshots`.

| Shortcut | Action |
|---|---|
| Ctrl+L | Focus the URL bar |
| Ctrl+R / Ctrl+Shift+R | Reload all / hard reload all |
| Ctrl+1…9 | Select a viewport |
| Ctrl+0 | Fit all devices |
| Esc | Close library/compare, leave maximize |

## Install

Download the installer for your OS from [Releases](https://github.com/DzakaAl/Viewport/releases):

| OS | File | How |
|---|---|---|
| Ubuntu, Debian | `viewport_*_amd64.deb` | Double-click it, or `sudo apt install ./viewport_*_amd64.deb` |
| Windows 10/11 | `viewport-*-windows-x64-setup.exe` | Run it. No administrator rights needed |
| macOS (Apple Silicon) | `viewport-*-macos-arm64.dmg` | Open it and drag Viewport onto Applications |

The builds are not code-signed, so the first launch needs a confirmation. Windows: **More info > Run anyway**.
macOS: open Viewport once, then **System Settings > Privacy & Security > Open Anyway**.

Then connect your agent (details in [docs/MCP.md](docs/MCP.md)):

```sh
claude mcp add viewport -- /path/to/viewport mcp
```

## Build from source

Requirements: Rust (stable), Node 24, cmake and ninja.

```sh
cargo install export-cef-dir --version 158.0.0 --locked
export-cef-dir --force "$HOME/.local/share/cef"
export CEF_PATH="$HOME/.local/share/cef"

npm --prefix ui ci && npm --prefix ui run build
cargo build --release
scripts/link-cef.sh release          # puts the CEF runtime next to target/release/viewport
./target/release/viewport
```

For UI work, run `npm --prefix ui run dev` and start the app with
`VIEWPORT_UI_DEV_URL=http://localhost:5173/`.

## How it works

One Rust process hosts a CEF window. The shell UI (React, Tailwind) is one Chromium view;
every device is another Chromium view placed over its slot in the grid, with its own
in-memory request context. Device emulation, screenshots and inspection go through the
DevTools protocol over CEF's in-process channel, so no debugging port is opened. A small
HTTP server on 127.0.0.1 serves the UI and a token-protected RPC endpoint that
`viewport mcp` talks to. See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

| Path | What it is |
|---|---|
| `app/src/engine.rs` | Viewport lifecycle, layout, emulation, CEF handlers |
| `app/src/automation.rs` | Clicks, typing, scrolling through real input events |
| `app/src/inspect.rs` | DOM, layout, overflow, accessibility, responsive report |
| `app/src/imaging.rs` | Grid sheets, baselines, pixel diff |
| `app/src/mcp.rs` | MCP server |
| `ui/` | Shell UI |
| `devices/` | Device presets (JSON) |

## License

MIT. IBM Plex Sans is used under the SIL Open Font License.
