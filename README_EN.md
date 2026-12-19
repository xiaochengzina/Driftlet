# Driftlet

> [中文版](README.md) | English

[![CI](https://github.com/xiaochengzina/Driftlet/actions/workflows/ci.yml/badge.svg)](https://github.com/xiaochengzina/Driftlet/actions/workflows/ci.yml) [![License: GPL v3](https://img.shields.io/github/license/xiaochengzina/Driftlet)](LICENSE) [![GitHub release](https://img.shields.io/github/v/release/xiaochengzina/Driftlet)](https://github.com/xiaochengzina/Driftlet/releases) ![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11-blue)

A Windows desktop skin manager built with Tauri 2 + Vite / vanilla TypeScript — a desktop-widget platform that is equally a desktop-utility platform. It presents web pages as desktop widgets, offering transparent windows, frameless windows, always on top, and pin to desktop.

**Driftlet carries two product identities**: it is a **desktop beautification / widget** tool — turning a web page into a small permanent fixture on your desktop, where looking good is the whole point — and it is a **desktop utility** platform (turning a web page into a little tool that actually works — reading information, driving the machine, producing output). Both share one `skin.json` spec, one 13-permission model, and one rendering container: **not two products — two uses of the same one.**

![Desktop widgets in action](docs/screenshots/zh-00-desktop-widgets.jpg)

| Light Theme | Dark Theme |
|:---:|:---:|
| ![Manager main interface (light)](docs/screenshots/en-01-manager-light.png) | ![Manager main interface (dark)](docs/screenshots/en-02-manager-dark.png) |

---

## Positioning: two kinds of use

| Kind | Primary goal | Ready-made examples in this repo |
|---|---|---|
| **Desktop beautification / widget** | Looks, atmosphere, a small permanent presence on the desktop | The bundled "Isles" family: `isles-clock` / `isles-calendar` / `isles-weather` / `isles-countdown` / `isles-timer` |
| **Desktop utility** | Getting work done: read information, drive the machine, produce output | Bundled `isles-monitor` (system monitor); the demo skins `sys-monitor` (system info suite) / `media-hub` (volume, transport, spectrum) / `toolbox` (clipboard, files, registry) / `deepseek-balance` (networked balance query + alert notifications) / `power-tools` (arbitrary-path file access, window control) / `web-view` (turn any site page into a desktop panel); plus the label/receipt silent-printing path (`skin_print` + the `printer` setting control) |

The dividing line is blunt: **if you closed this skin, would you know less, or get less done?** If yes, it is a utility; if not, it is decoration. Both are written exactly the same way (one folder, one `skin.json`) — the only difference is which permissions you declare and what the page does. A skin can also be both: `isles-monitor` is a designed desktop ornament *and* a monitoring tool.

## Features

- Install, uninstall, load, and reload skins
- Install/update skins from `.dskin` skin packages (zip format); updates preserve user settings data
- Double-click a `.dskin` file to bring up the install wizard directly (the installer registers the file association)
- Skin permission model: sensitive capabilities must be declared in `permissions` in `skin.json` (13 kinds: registry / Shell / system control (open links / power & Recycle Bin) / clipboard / microphone / arbitrary-path file access / skin window control / media control / notifications / silent printing / system info / network requests / opening web links); the install wizard lists them one by one and flags them with a three-tier high/medium/low risk grading (see "Security Model")

| Install Wizard |
|:---:|
| ![Install wizard](docs/screenshots/en-07-install-wizard.png) |

- Custom skin settings: declare config items in `skin.json` (24 control types + groups + descriptions); the config panel is generated automatically
- Adjust a skin's opacity, position, size, and zoom (the "Window" tab can enable resize-by-dragging: shows a frame hint, drag edges/corners to resize directly; zoom scales the whole window and its content from 50%–200%)
- Always on top / pin to desktop (mutually exclusive, pin to desktop by default), disable dragging
- Click-through (per-skin toggle on the "Window" tab, off by default): clicks and scrolls pass through to the window or desktop below — combined with pin-to-desktop the skin becomes a pure display widget
- Capture preview images for skins
- Tray icon management; closing the main window destroys it to reclaim the renderer process memory (~80 MB) — summoning it back from the tray rebuilds the window (page reload ~1 s)
- Same-site skins share one renderer process by default (about a quarter less memory); renderer crashes/hangs reload and recover automatically, and repeated crashes auto-fall back to per-skin processes with a notice
- Autostart, dark/light theme switching
- Right-click a skin window to open the skin menu (open config / refresh / hide / unload, plus a window-behavior quick-toggle section: always-on-top / lock position / click-through / resize by dragging / edge snapping; skins can register custom menu items)
- Focus Mode: one click (nav-bar panel / global hotkey / tray check) enters a do-not-disturb desktop — by the chosen action tier it hides (default; instant restore, state kept), freezes (static frame, much lower CPU, skins stay visible), or unloads (reclaims all memory) every non-whitelisted skin, and restores from the entry snapshot on exit; the whitelist exempts checked skins from all three tiers; optionally auto-enters when a fullscreen app (game / fullscreen video) is detected and auto-exits 5 s after it ends; mode state and snapshot are persisted, so a crash or quit never loses the restore point. The hotkey defaults to Ctrl+Shift+Alt+D, changeable or disabled in the Focus Mode panel

| Skin Settings | Focus Mode |
|:---:|:---:|
| ![Editor - Skin Settings tab](docs/screenshots/en-03-editor-skin-settings.png) | ![Focus Mode panel](docs/screenshots/en-04-focus-mode.png) |

- Tray "Skin Visibility" submenu: one checkable row per loaded skin, click to toggle that skin's visibility, with the check state synced in real time with the editor, the right-click menu, and the global hotkey; Alt+F4 on a skin window only hides it (never destroys) — call it back via this check or the editor button
- Tray "Freeze Skins" submenu: one checkable row per loaded skin; checking it freezes that skin's picture on the desktop (~1 fps slow tick, animations paused, much lower CPU), unchecking restores full speed immediately; the skin editor's "Window" tab and the skin's right-click menu offer the same Freeze / Unfreeze entry
- Tray "Refresh All Skins" / "Unload All Skins": reload or unload every loaded skin in one batch
- Hidden skins pause rendering by default (Settings toggle): hidden skins are throttled like background tabs — animations and rendering paused, timers slowed; a timer skin hidden for more than 5 minutes may fire up to ~1 minute late
- Per-skin visibility shortcut: each skin can record a combo in the editor to toggle just that skin's visibility (saving is refused when it duplicates the global hotkey / another skin's combo or is taken by another program)
- Browser refresh/navigation shortcuts like F5 are blocked in both the manager and skin windows — pages cannot be refreshed by keystroke; the window lifecycle belongs entirely to the manager
- Layout backup: export/import all settings and skins as a single zip from the Settings page (for migration or sharing; the import review shows the permission declarations of the skins inside, same conventions as the install wizard; selective import supported — checking skins in the review list switches to merge mode, replacing only the checked skins and merging their config and layouts, everything else untouched)
- Layout presets: save the current desktop state (load set + each skin's position/size/visibility) as a named preset and apply it with one click; the tray menu lists presets too

| Settings | Layout Presets |
|:---:|:---:|
| ![Settings page](docs/screenshots/en-05-settings.png) | ![Layout presets panel](docs/screenshots/en-06-layouts.png) |

- Skin groups: custom grouping with fold/unfold, rename and checkbox-based member editing; batch load/unload/hide/show for all members of a group, or delete a whole group together with its skins (two-step confirmation)
- **Command-line control plane**: the installed `driftlet.exe` is also a command-line tool — `driftlet.exe --help` lists everything. `status` / `list` / `window` / `layouts` are read-only and always available (`list <skin id>` gives every setting its current value and whether it is overridden, and `window <skin id>` reads the window config), `logs` reads host warnings plus skin console output (also a read, but log lines carry paths and URLs, so it sits behind the switch), while `load` / `unload` / `install` / `remove` / `apply-layout` (by name or id) / `set-setting` / `set-window` / `send-event` (dispatch a custom event into a skin page) (changing the window config), `backup-export` and `backup-import` are write operations that require turning on "Allow command-line control of this Driftlet" under Settings → Advanced (**off by default**). Every write operation that has a reliable inverse (load/unload, changing a setting, changing the window config, a fresh install, applying a layout) can be undone from the manager's notification strip; removing a skin, importing a backup (a wholesale overwrite), exporting a backup, and an overwrite install have no reliable inverse, so no Undo button is offered for them. `--json` emits stable error codes for scripts and coding agents. **`backup-import` takes two steps**: the first command only lists the package's skins with their permission declarations and returns a confirmation id; `driftlet.exe confirm <id>` performs the overwrite (the id is bound to the package content, so swapping the file between the steps voids it)
- Skin duplication: create an independent copy of a skin (separate settings/preview/permissions), and pull the source's latest content into the copy with one click after the source is updated
- Startup update check (on by default, can be turned off in Settings): once a new GitHub release is found it prompts immediately and downloads the installer in the background — direct connection and acceleration mirrors race in parallel with segmented downloading (slow/failed direct downloads no longer force a manual trip to the web page; the official SHA-256 of the installer is verified throughout), a progress bar shows during the download, and the primary button turns into "Install now" when done; only on download failure does it fall back to the "Go to download page" flow
- About panel (pinned at the bottom of the nav bar): app version, the public repository link (one click to open in the system browser), the full user agreement (same source as the installer's license page, shown in Chinese or English following the UI language), and a manual "Check for updates" entry

---

## Requirements

- Windows 10/11 (some features rely on the Win32 API)
- Node.js ≥ 22 (the `engines` field in `package.json` pins the floor; CI runs on 22)
- Rust / Cargo (required by Tauri 2)
- WebView2 Runtime (bundled with Win11; must be ≥ 111 — an evergreen build from March 2023 or later, the container-queries/color-mix baseline for the bundled skins. The installer auto-upgrades an older runtime on install/update; if it somehow went stale afterwards, a startup notice offers a one-click update; **fully offline machines**: the Releases page also carries a `-offline` installer with the full runtime embedded — zero network needed throughout, and an already-installed older runtime is upgraded in place from it, never touching the online updater)

---

## Quick Start

```bash
# Clone the repository
git clone <repo-url>
cd Driftlet

# Install dependencies
npm install

# Development mode
npm run tauri dev

# Build the production bundle
npm run tauri build
```

---

## Project Structure

```
├── src/                  # Frontend source
│   ├── js/               # Vanilla TypeScript (app.ts entry)
│   └── css/              # Styles
├── src-tauri/src/        # Rust backend
│   ├── commands.rs       # Tauri IPC commands (manager commands uniformly guarded by require_manager)
│   ├── lib.rs            # App startup, state, auto-loading
│   ├── desktop.rs        # Windows "pin to desktop" implementation
│   ├── window/factory.rs # Skin window creation / frameless subclassing
│   ├── window/snap.rs    # Edge snapping (rewrites coordinates in place during WM_MOVING)
│   ├── skin/             # Skin scanning, loading, config, .dskin package installation
│   └── skin_api/         # System info and sensitive-capability commands callable by skins (require_perm authorization)
├── src-tauri/capabilities/ # Window permissions: default.json (main window) / log.json (log window) / skin.json (skin windows, empty permissions)
├── examples/             # Official skin family "Isles" sources (shared base / isles-* skins, bundled into the installer as the "Default Skins" group)
├── demos/                # Demo skin sources (reference; shipped as standalone .dskin, not bundled)
│   ├── controls-demo/        # Demo of all settings controls (bilingual; UI language follows the manager)
│   ├── sys-monitor/          # System monitor (the read-only system-info API set)
│   ├── media-hub/            # Media console (volume / media / spectrum / notifications)
│   ├── toolbox/              # Local toolbox (clipboard / files / registry / commands / links / power / settings read-write)
│   ├── deepseek-balance/     # DeepSeek balance auto-query (networked-skin reference; low-balance alert + notification + top-up; API key stored via a password field)
│   ├── power-tools/          # Permission-capability demo (arbitrary-path file access file_system high-risk / cross-skin window-config control control medium-risk)
│   ├── web-view/             # Web view (generic skin embedding any site page in an iframe: local shell + full bridge, zero permissions)
│   ├── driftlet.js           # Optional wrapper: named command functions + event helpers (copy into a skin folder)
│   └── driftlet.d.ts         # Type definitions for the bridge and all commands (editor autocomplete)
├── tools/
│   └── skin-schema/      # Single source of truth for the skin manifest and packaging contract (shared by the GUI and the CLI)
└── docs/                 # Development docs
    ├── 皮肤开发指南.md    # Interface docs and specs for skin creators
    ├── skin-development-guide.md   # Skin development guide (English)
    ├── 关键机制.md        # Window / desktop layer implementation details (do not regress)
    ├── critical-mechanisms.md      # Critical mechanisms (English counterpart)
    ├── 架构与机制总览.md  # Developer overview (architecture / runtime mechanisms / design decisions, merging critical mechanisms)
    └── architecture-and-mechanisms.md  # Architecture & mechanisms overview (English)
```

---

## Skin Development

> For the full interface documentation and specs, see [`docs/skin-development-guide.md`](docs/skin-development-guide.md); this section is a quick start.

In development builds (`npm run tauri dev`), a loaded skin can reload automatically when its files are saved (300 ms debounce) — no manual right-click refresh needed; hot reload is off by default and takes effect once enabled on the Settings page.

A skin is a standalone folder containing at least:

```
my-skin/
├── skin.json        # Skin metadata / window defaults
├── index.html       # Entry page
└── ...              # Images, css, js, and other resources (all inside the skin folder)
```

### skin.json Example

```json
{
  "id": "my-skin",
  "name_zh": "我的皮肤",
  "name_en": "My Skin",
  "version": "1.0.0",
  "author": "You",
  "description_zh": "一个简单的桌面挂件",
  "description_en": "A simple desktop widget",
  "entry": "index.html",
  "window": {
    "width": 300,
    "height": 200,
    "transparent": true,
    "always_on_top": false,
    "on_desktop": true,
    "resizable": false,
    "zoom": 1.0,
    "opacity": 0.95
  }
}
```

### Draggable Region

Add the `.drag-region` class to an element in the HTML to make it drag the skin window:

```html
<div class="drag-region">
  <!-- Content here can drag the window -->
</div>
```

### Adaptive Layout

The skin window size can be changed by the user at any time (via values in the manager panel, or by dragging the frame when `resizable` is enabled), so the skin layout must be adaptive: elements must not overflow the window's visible area, and no window-level scrollbars may appear. For the spec and the two paradigms (scale-to-fit / fill + internal scrolling), see `docs/skin-development-guide.md` §3.3; the example skin has been adapted accordingly.

### Calling Backend Commands

Inside a skin, backend commands are called through the injected bridge (recommended entry `window.driftlet`; `window.__DESK_PP__` is the same object under its legacy name, kept forever):

```js
if (window.driftlet?.invoke) {
  const [cpu] = await window.driftlet.invoke('get_cpu_info');
  console.log(cpu.usage); // total usage %; rate readings return 0 on the first call (baseline) — poll once per second
}
```

The optional wrapper `demos/driftlet.js` turns commands into named functions like `Driftlet.getCpuInfo()` (with `driftlet.d.ts` for editor autocomplete); the full command list and contracts are in `docs/skin-development-guide.md` chapter 5.

### Custom Settings

A skin can declare config items with the `settings` array in `skin.json`; the manager's config panel will show a dedicated "Skin Settings" tab, automatically generating the corresponding controls from the declarations, with values persisted in the global config:

```json
"settings": [
  { "key": "title",        "type": "text",        "label_en": "Title",       "default": "Hello" },
  { "key": "notes",        "type": "longtext",    "label_en": "Notes",       "default": "" },
  { "key": "alarm_time",   "type": "time",        "label_en": "Alarm Time",  "default": "07:30" },
  { "key": "start_date",   "type": "date",        "label_en": "Start Date",  "default": "2026-01-01" },
  { "key": "show_seconds", "type": "boolean",     "label_en": "Show Seconds","default": true },
  { "key": "features",     "type": "multiselect", "label_en": "Enabled Features", "default": ["a"],
    "options": [ { "value": "a", "label_en": "Feature A" }, { "value": "b", "label_en": "Feature B" } ] },
  { "key": "mode",         "type": "radio",       "label_en": "Mode",        "default": "auto",
    "options": [ { "value": "day", "label_en": "Day" }, { "value": "night", "label_en": "Night" }, { "value": "auto" } ] },
  { "key": "accent_color", "type": "palette",     "label_en": "Accent Color","default": "#ff3333",
    "options": [ { "value": "#ff3333" }, { "value": "#4da3ff" } ] },
  { "key": "active_range", "type": "timerange",   "label_en": "Active Range",
    "default": { "start": "2026-07-20 12:00:00", "end": "2026-08-20 00:00:00" } },
  { "key": "level",        "type": "slider",      "label_en": "Intensity",   "default": 60, "min": 0, "max": 100, "step": 1 },
  { "key": "refresh_ms",   "type": "number",      "label_en": "Refresh Interval", "default": 1000, "min": 100, "max": 10000 },
  { "key": "tasks",        "type": "tasklist",    "label_en": "Task List",   "default": ["Sample task"] }
]
```

Supported `type` values and value formats:

| type | Control | Value Format | Notes |
|------|---------|--------------|-------|
| `text` | Short text input | `"string"` | ≤256 chars |
| `longtext` | Long text input | `"string"` | Multi-line, ≤4000 chars |
| `password` | Password input (masked) | `"string"` | ≤256 chars; the value is not injected into the page — see the note below the table for how to read it |
| `time` | Time picker (24h, second precision) | `"HH:MM"` or `"HH:MM:SS"` | |
| `date` | Date picker | `"YYYY-MM-DD"` | |
| `datetime` | Date-time picker | `"YYYY-MM-DD HH:MM:SS"` | Empty string = unset |
| `boolean` | Toggle switch | `true / false` | |
| `multiselect` | Multi-toggle group | `["a","b"]` | Requires `options`; the value is a subset of the selected items |
| `radio` | Exclusive toggle group | `"a"` | Requires `options`; only one per group |
| `weekdays` | Weekday picker | `["mon","wed"]` | Multi-select Mon–Sun, fixed options |
| `select` | Dropdown select | `"a"` | Requires `options` |
| `font` | Font picker | `"Microsoft YaHei UI"` | Enumerates installed system fonts; empty string = default |
| `palette` | Palette | `"#rrggbb"` or `"#rrggbbaa"` | `options` as preset colors (optional; includes custom color picking and an opacity slider) |
| `number` | Number input | `number` | Optional `min` / `max` / `step` |
| `slider` | Slider | `number` | Optional `min` / `max` / `step`, defaults 0/100/1 |
| `stepper` | Number stepper | `number` | −/+ buttons step by `step` (default 1); optional `min` / `max` (buttons disable at the bounds) |
| `timerange` | Time range (second precision) | `{ "start": "YYYY-MM-DD HH:MM:SS", "end": "..." }` | Empty string means unset |
| `tasklist` | Task list (add/delete/edit) | `["Item 1","Item 2"]` | |
| `todolist` | Todo list (checkable) | `[{ "text": "...", "done": true }]` | Skins can write back via `skin_set_setting` |
| `datetasklist` | Dated task list | `[{ "time": "YYYY-MM-DD HH:MM:SS", "text": "..." }]` | Each task carries a date-time; time may be empty |
| `file` | File picker | `"D:\\pics\\cat.png"` | The manager opens the system dialog; the value is an absolute path (≤1024 chars), empty string = unset; `filters` restrict extensions |
| `directory` | Folder picker | `"D:\\data"` | Same, for folders; `filters` ignored |
| `gpu_adapter` | GPU adapter picker | `"0x0001A2B3_0x0000F0E1"` | The manager enumerates the machine's GPUs at render time to build the dropdown; value = LUID (stable identifier), empty string = first entry (auto) |
| `printer` | Printer picker | "HP LaserJet M110w" | The manager enumerates the machine's printers at render time (default/offline tagged); value = printer name, empty string = system default, used to target `skin_print` |

Values of type `password` are **not baked into the page with the bridge's `settings`** (all skins share the same origin under skin://, so anything injected into the page could be scraped by other skins); instead, read them on demand inside the skin with the `skin_get_setting` command — `await driftlet.invoke('skin_get_setting', { key: 'my_key' })`. Identity is taken from the calling window, so a skin can only read its own values.

The `label_zh` / `label_en` of each `options` entry may be omitted, falling back to displaying the `value`; each setting can also carry a `description_zh` / `description_en` note shown below the control's label (text fields come in `*_zh` / `*_en` pairs — the UI language's field wins, missing falls back to the other; the legacy unsuffixed names `label` / `description` are still accepted, see §4.5 of `docs/skin-development-guide.md`):

```json
{ "key": "level", "type": "slider", "label_en": "Intensity", "description_en": "0 to 100; affects the particle count", "default": 60 }
```

### Groups

Settings can specify a group name with `group_zh` / `group_en` (the legacy unsuffixed `group` is still accepted); the "Skin Settings" tab places controls of the same group into one card (consistent with the section style of the "Window" tab). Groups are ordered by first appearance; controls without a group name go into the untitled card at the top:

```json
"settings": [
  { "key": "title", "type": "text", "label_en": "Title", "group_en": "Text", "default": "Hello" },
  { "key": "notes", "type": "longtext", "label_en": "Notes", "group_en": "Text", "default": "" },
  { "key": "accent_color", "type": "palette", "label_en": "Accent Color", "group_en": "Appearance", "default": "#ff3333" }
]
```

Reading and listening inside a skin:

```js
// Initial values: baked in by the injected bridge before the page loads
const settings = window.driftlet?.settings || {};
console.log(settings.accent_color);

// Runtime changes: pushed in real time when settings change in the manager, no reload needed
document.addEventListener('desk-setting-changed', (e) => {
  const { key, value } = e.detail;
  // Apply the new value...
});
```

Reference example: `demos/controls-demo` (demo of all 24 control types; the UI language follows the manager).

### Installing Skins

1. In the manager, click "+ Add Skin" and choose a `.dskin` skin package (user settings data is preserved on update).
2. With the installed build, you can also **double-click a `.dskin` file** directly: it launches Driftlet and pops up the install wizard; confirm to install (the file association is registered by the installer; the portable exe has no such entry).
3. During development, you can copy the skin folder directly into `<install dir>\skins\`.

A `.dskin` is just the skin folder zipped up (with `skin.json` at the root declaring `id`/`version`) and renamed. Two ways to build one, both running the same validation and exclusion rules:

- In the manager, click **Package .dskin** — a dialog first shows the skin info for you to confirm or edit the name / author / version (the edit applies to the exported package only and never touches the installed skin), then you pick where to save.
- From the command line (no Node.js or Rust toolchain needed — the installed Driftlet binary ships it):

```
driftlet.exe pack <skin folder> [output dir] [--name NAME] [--author AUTHOR] [--version 1.2.3]
```

See `docs/skin-development-guide.md` §8 for details.

---

## Security Model

A third-party skin is **networked local code** (a full Chromium web page + backend command calls) — treat it with that trust model. Driftlet's lines of defense:

- **No administrator rights needed**: every capability works as a standard user (the manifest is asInvoker); if launched from an elevated terminal/launcher, the app notifies you once (consequences: shell-permissioned skins can silently run commands with full administrator rights; Explorer→manager .dskin drag is blocked — double-click or the file picker work instead) — "Yes" = continue and never ask again, "No" = exit (`DRIFTLET_ALLOW_ELEVATED=1` also opts out; debug builds skip the notice by default). No automatic demotion: the scheduled-task route trips behavioral AV detection and token APIs require admin privileges that standard users elevated via UAC don't have — both routes were field-tested and removed.

- **Permission declaration**: 13 kinds of sensitive capabilities — registry, Shell, system control (open links / lock / sleep / shutdown / empty Recycle Bin), clipboard, microphone, arbitrary-path file read/write (`file_system`), cross-skin window-config & lifecycle control (`control`), media reads & control (`media`), system notifications (`notify`), silent printing (`print`), read-only system info (`sys_info`), network requests (`network`), and opening web links (`open_link`) — must be declared in `permissions` in `skin.json` before they can be called, and the backend enforces per-command checks; the install wizard lists each declaration with a three-tier grading (high risk `shell` / `system` / `file_system` in red, medium risk `registry` / `clipboard` / `mic` / `control` in yellow, low risk `media` / `notify` / `print` / `sys_info` / `network` / `open_link` in blue). Link opening accepts only an http(s)/mailto/ms-settings URI whitelist — the local-path arm was removed entirely (an executable-extension blacklist is negative enumeration that can never keep up with the execution surface); skins that genuinely need to open local files declare the `shell` permission instead.
- **Manager commands are callable only from the manager window**: all management commands (load / unload / settings, etc.) verify the caller window's identity; calls from skin windows are always rejected (with only a few harmless self-action exceptions such as dragging and frame resizing — see `policy.rs` for the authoritative list). Every IPC command is registered with its caller tier in the policy table at `src-tauri/src/policy.rs`, and a completeness test enforces "a new command must be registered and carry the matching gate in its body" — a missing gate fails the build instead of relying on human review.
- **The command-line control plane is off by default**: `driftlet.exe`'s control plane runs over a local named pipe, and because its entry point is not a Tauri command the `policy.rs` table cannot cover it — it carries its own op tier table (`cli_proto.rs`, Read/Write tiers, exhaustive match + completeness tests). Every request must carry `cli.token` from the config directory (`%LOCALAPPDATA%`, NTFS ACL granting only the current user and SYSTEM): that boundary blocks **other logged-in users and accidentally connecting to a different instance**; a process already running as the same user can read the file, so the real defense is that **writes are off by default** — enabling the switch exposes every write operation to any process running as you on this machine, including backup import's wholesale overwrite, and the settings-page wording says exactly that. Backup import asks for one extra `confirm` step (it first returns the package's skins and permission declarations), but that is a **misfire guard, not a privilege boundary** — a same-user process can read the first step's result and complete the second. Read-only commands (`status` / `list`) are not gated, though password-type settings leave `list` masked — both their value and their manifest default.
- **Zero grants for skin windows**: skin windows get no Tauri core/plugin permissions from capabilities; they can only reach backend commands through the injected bridge `__DESK_PP__.invoke`. 
- **File sandbox**: a skin's file reads/writes are confined to its own folder (absolute paths and `..` escapes rejected); `skin.json` / `settings.json` are write- and delete-protected. Even a skin holding `file_system` cannot mutate the app data roots (skins/config), the update directory, or the program directory — blocking silent self-escalation via skin.json edits and tampering with files the host later executes (installer / exe / dll).
- **Update-channel integrity**: the auto-downloaded installer's SHA-256 is recorded at download time (inside the version marker), and "Install now" re-verifies marker completeness + a version newer than the running one + a matching file hash before executing — the trusted "install the official update" action can never execute an installer rewritten by a third party.
- **Cross-skin isolation of settings values**: `settings.json` is intercepted by the skin:// protocol (including 8.3 short-name, ADS, and other bypass tricks), so skin A cannot read skin B's settings; `password` values never land on the page and are dispensed by `skin_get_setting` based on window identity.
- **`.dskin` install hardening**: extraction guards against zip-slip and zip bombs (metered by actual decompressed bytes); size/file-count limits 256MB / 1GB / 10000; staged, rollback-style installation that leaves the old version intact on failure.

---

## Code signing policy

**Installers are currently published unsigned.**

- **Current status**: the Release workflow produces unsigned installers (`driftlet-setup-unsigned`). Windows Defender / antivirus products may machine-learning-flag unsigned Tauri/Rust desktop apps (e.g. Trojan:Win32/Bearfoos.A!ml) — a known phenomenon for unsigned binaries, not malware.
- **False-positive handling**: verify first, submit second — on a detection, first make sure the machine has the latest Security Intelligence Update ([signature updates](https://www.microsoft.com/en-us/wdsi/defenderupdates)); if detection persists, the file is submitted to the [Microsoft submission portal](https://www.microsoft.com/en-us/wdsi/filesubmission) as "incorrect detection", attaching the affected machine's diagnostic data (`MPSupportFiles.cab`, produced by `mpcmdrun.exe -GetFiles`). Preemptive submissions without a live detection are closed with no action and achieve nothing.
- **Future plans**: apply for free code signing once the project gains broader community recognition, or purchase a commercial code-signing certificate (e.g. Azure Trusted Signing).
- **Verifiable builds**: installers are built by the public repository's GitHub Actions workflow (`.github/workflows/release.yml`); every artifact maps to a public commit, so anyone can compare source and binary.

---

## Privacy

The app has **no accounts, no telemetry, no usage analytics, and no ad tracking**, and it never collects or transmits personally identifiable information to any server; configuration, skins, and skin setting values all stay on your machine (see "Runtime Data Locations"; the installed build deletes them on uninstall). The app itself performs only these four kinds of network activity:

1. **Startup update check** (on by default, can be turned off entirely in Settings): queries `api.github.com` for the latest release of this repository. The request carries only a `User-Agent` header (e.g. `Driftlet/1.2.3`, containing the app name and current version) and no user data.
2. **Installer download** (only after the update check finds a new version and you confirm in the update dialog): fetches the installer from GitHub releases or from the public mirror prefixes listed in the source code, verifying the official SHA-256 throughout.
3. **Opening links**: only when you click buttons such as "Go to download page", the app opens fixed addresses in your default browser.
4. **Installer**: when the WebView2 Runtime is missing, the installer downloads its bootstrapper from an official Microsoft link (`go.microsoft.com`).

Beyond these four, the app itself makes no network requests. **Third-party skins** are local code you choose to install: a skin declaring the `network` permission may access the network on its own — including third-party services, potentially with credentials you deliberately entered in that skin's settings (such as an API key). The install wizard lists every permission declaration with risk grading before you confirm. Data handling by third-party skin authors is outside the scope of this section; judge each skin's trustworthiness yourself.

---

## Runtime Data Locations

All data lives alongside the install directory (portable mode):

- Skins directory: `<install dir>\skins\`
- Global config: `<install dir>\config\config.json` (Window-tab data and global settings)
- Skin settings values: `<install dir>\skins\<skin id>\settings.json` (user values from the "Skin Settings" tab; travels with the skin folder and is preserved when the skin is updated)

Note: configs stored by older versions under `%APPDATA%\com.driftlet.app\` are migrated automatically on first launch; if the install directory is not writable (e.g., a protected Program Files location), the app falls back to `%APPDATA%\com.driftlet.app\`.

---

## Notes

- "Always on top" and "pin to desktop" are mutually exclusive — one of them is always active, defaulting to "pin to desktop".
- Skin windows stay frameless via a custom Win32 subclass; read `docs/critical-mechanisms.md` (English counterpart of the Chinese `docs/关键机制.md`) before touching any window / desktop layer code.
- Skin resources are all loaded through the custom `skin://` protocol; put any external file references inside the skin folder.

---

## Dev / Build Commands

```bash
npm run dev           # Start the Vite frontend only
npm run build         # Build the frontend to dist/
npm run tauri dev     # Development mode (frontend + Tauri)
npm run tauri build   # Production installer build
npm run build:installers # One compile, two installers: standard + offline (full WebView2 runtime embedded; fetching it needs network once; the offline build runs first and is renamed with a <-offline> suffix immediately, so the two never overwrite each other)
```

Installer artifacts (NSIS only, `bundle.targets = ["nsis"]`; the installer is Chinese-English bilingual and automatically follows the system UI language):

- NSIS: `src-tauri/target/release/bundle/nsis/Driftlet_<version>_x64-setup.exe` (the offline variant is `..._x64-setup-offline.exe`)

Note: `nsis.languages = ["English", "SimpChinese"]` — at runtime the installer matches the system language automatically, falling back to the **first** entry in the array when there is no match, so English must come first (Chinese systems → Simplified Chinese, everything else → English). An MSI used to be produced as well; it is no longer generated.

Backend-only checks:

```bash
cd src-tauri
cargo check
cargo build --release
```
