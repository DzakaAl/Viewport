# Viewport MCP server

`viewport mcp` is a Model Context Protocol server on stdio. It does not start a browser.
It forwards tool calls to the Viewport app that is already open, through a local
endpoint on `127.0.0.1` protected by a random token. The app writes the port and token
to `~/.config/viewport/control.json` (mode 0600) at startup.

## Connect

Open the Viewport app first, then:

**Claude Code**

```sh
claude mcp add viewport -- /path/to/viewport mcp
```

**Claude Desktop** (`claude_desktop_config.json`)

```json
{
  "mcpServers": {
    "viewport": { "command": "/path/to/viewport", "args": ["mcp"] }
  }
}
```

On Windows use `C:\\path\\to\\viewport.exe`. Any MCP client that speaks stdio works the same way.

Set `"env": { "VIEWPORT_AUTOSTART": "1" }` to let the MCP server launch the app when it
is not running.

## Tools

Every viewport-specific tool takes `id` from `get_viewports`. Sizes and coordinates are
CSS pixels of the emulated device. Locators: CSS (default or `css=`), `text=Sign in`,
`role=button[name="Save"]`, `xpath=//...`.

| Group | Tools |
|---|---|
| Viewports | `get_viewports`, `list_devices`, `add_viewport`, `remove_viewport`, `resize_viewport`, `set_device`, `set_orientation`, `maximize_viewport` |
| Screenshots | `get_screenshot`, `get_screenshot_all`, `get_screenshot_grid`, `save_baseline`, `compare_screenshots` |
| Browser control | `navigate`, `navigate_all`, `reload_viewport`, `reload_all`, `go_back`, `go_forward`, `click_element`, `fill_element`, `select_option`, `type_text`, `press_key`, `scroll_viewport`, `hover_element` |
| DOM and layout | `inspect_dom`, `inspect_element`, `inspect_layout`, `inspect_accessibility`, `inspect_responsive_breakpoints` |
| Debugging | `inspect_overflow`, `inspect_console`, `inspect_network`, `inspect_performance` |
| Analysis | `compare_viewports`, `detect_layout_issues`, `run_responsive_test`, `get_responsive_report` |

Screenshots come back as MCP `image` content (PNG), so vision models see the real pixels.
They are downscaled to 1568px on the longest side by default (`max_size` changes this).

## A typical fix-and-verify loop

1. `get_viewports`, then `get_screenshot_grid` for an overview.
2. `run_responsive_test` for evidence: overflow, clipped content, overlapping controls,
   small text and tap targets, broken images.
3. `get_screenshot`, `inspect_overflow`, `inspect_layout` on the viewports that look wrong.
4. `save_baseline` (name `before`).
5. Edit the site's source with the agent's own file tools. Viewport never writes source files.
6. `reload_all`, then `compare_screenshots` and `run_responsive_test` again.

This loop was run end to end with Claude Code (Sonnet) against `tests/fixture/index.html`:
it saved a baseline, found the 523px sideways scroll on iPhone, the overflowing 900px box,
the `nowrap` navbar and the 10px text, edited the file, reloaded, re-tested (only the
intentionally broken image remained) and compared screenshots.

Example prompt:

> Check every open viewport of this site for responsive problems in the navbar, typography,
> cards, spacing and overflow. Fix what you find without changing the visual identity,
> then re-test all viewports and show me the before/after comparison.

## Safety

- The endpoint only listens on loopback, checks the token, and rejects foreign `Host`
  and browser `Origin` headers.
- Pages under test get no Node or app bindings. Camera, microphone, notifications and
  geolocation are denied. Popups open in the same viewport.
- A click that submits a form on a non-local site returns `CONFIRMATION_REQUIRED`; the
  agent must ask the user and retry with `confirm: true`.
- No tool runs shell commands or touches the file system outside Viewport's data folder.

## Troubleshooting

| Message | Fix |
|---|---|
| `Viewport app is not running` | Open the app, or set `VIEWPORT_AUTOSTART=1`. |
| `Viewport rejected the token` | Restart the app; it rewrites `control.json`. |
| `VIEWPORT_NOT_FOUND` | Call `get_viewports`; ids change when viewports are removed. |
| `ELEMENT_COVERED` | A modal or banner is on top. Close it first or click the covering element. |
| `error while loading shared libraries: libcef.so` | Run the `viewport` binary from the release folder; it looks for CEF next to itself. |
