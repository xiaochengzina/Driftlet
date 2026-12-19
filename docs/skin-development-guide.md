# Driftlet Skin Development Guide

> [中文版](皮肤开发指南.md) | English

> The complete API documentation and specification for skin creators. After reading this document you can develop, debug, package, and publish a Driftlet skin on your own.
> This document covers Driftlet 1.x (currently 1.3.0). For internal implementation details (mechanisms that must not regress), see `docs/critical-mechanisms.md`.

---

## Contents

1. [What Is a Skin](#1-what-is-a-skin)
2. [skin.json Reference](#2-skinjson-reference)
3. [Page Development Conventions](#3-page-development-conventions)
4. [Custom Settings (settings)](#4-custom-settings-settings)
5. [Bridge API (window.driftlet)](#5-bridge-api-windowdriftlet)
6. [Security Model](#6-security-model)
7. [Development Workflow and Debugging](#7-development-workflow-and-debugging)
8. [Packaging and Distribution (.dskin)](#8-packaging-and-distribution-dskin)
9. [Release Checklist](#9-release-checklist)
10. [Example Skins](#10-example-skins)

---

## 1. What Is a Skin

A skin = a standalone folder containing a small web page (HTML/CSS/JS), displayed by Driftlet as a transparent, frameless desktop window. A skin window can be always on top or pinned to the desktop layer, and supports dragging, edge snapping, whole-window zooming, a right-click menu, preview images, and custom settings.

There are two roads a skin can take, written exactly the same way and differing only in purpose: **desktop beautification / widget** (looks first — layout, motion, mood), or **desktop utility** — a web page turned into a small permanent tool: reading information (system monitors, network balances, clipboard), driving the machine (volume and media transport, notifications, silent label/receipt printing), or producing output (to-do lists, task lists, printed pages). The dividing line is blunt: **if you closed this skin, would you know less, or get less done?** Utility skins in particular should think permissions through first — declare only what you actually use, because the install wizard shows every declaration to the user one by one.

### 1.1 Minimal Structure

```
my-skin/
├── skin.json        # required — skin metadata / window config / custom settings declarations
├── index.html       # required — entry page
└── ...              # images, css, js and other assets (must live inside the skin folder)
```

Optional files:

- `preview.png` / `preview.jpg` / `preview.jpeg` — the preview image in the manager's list (specs and recommended resolution in §8.4); can also be generated with "Capture Preview" in the manager's config panel.

### 1.2 How It Works (30-Second Version)

- The manager creates a WebView2 window (transparent, frameless) for each loaded skin; the page is loaded from the skin folder via the `skin://` custom protocol.
- **Before** the page loads, the manager injects the bridge script `window.__DESK_PP__` into the HTML (current setting values, drag takeover, right-click menu takeover, command channel) — the bridge is already ready when skin scripts run; no waiting needed.
- All of a skin's "system capabilities" (system info, file read/write, notifications, etc.) are obtained by calling backend commands through `__DESK_PP__.invoke`; sensitive capabilities require permission declarations in `skin.json` (§2.3).
- The window lifecycle (load, refresh, unload, position, size, opacity, always on top / pin to desktop) is entirely the manager's job; a skin only cares about its page — it never creates, moves, or closes its own window.
- An Alt+F4 close request is intercepted and downgraded to hiding the window — bring it back with the global hotkey (default Ctrl+Shift+Alt+D) or the tray checkbox; programmatic closes (unload / reload / quit) are unaffected.
- The manager and all skin windows uniformly disable WebView2 browser accelerator keys: F5 / Ctrl+R / Ctrl+F5 refresh, Ctrl+P print, Alt+Home, F12 and the like are all dead (editing keys like Ctrl+C/V are unaffected) — pages cannot be refreshed or navigated by keystroke. The single exception is Developer mode: with Settings → Advanced → Developer mode on, F12 / Ctrl+Shift+I inside a skin window opens DevTools (§7.1).

### 1.3 Five-Minute Quickstart

A complete, runnable minimal skin — two files, copy and go:

`hello/skin.json`:

```json
{
  "id": "hello",
  "name_en": "Hello",
  "version": "1.0.0",
  "window": { "width": 260, "height": 120, "on_desktop": true },
  "settings": [
    { "key": "text", "type": "text", "label_en": "Text", "default": "Hello, Driftlet!" }
  ]
}
```

`hello/index.html`:

```html
<!DOCTYPE html>
<html>
<head>
  <meta charset="UTF-8" />
  <style>
    html, body { height: 100%; margin: 0; }
    body { background: transparent; overflow: hidden; }
    .card {
      width: 100%; height: 100%; box-sizing: border-box;
      display: flex; align-items: center; justify-content: center;
      background: rgba(20, 24, 32, 0.85); color: #fff;
      border-radius: 12px; font: 14px/1.4 sans-serif; user-select: none;
    }
  </style>
</head>
<body>
  <div class="card drag-region" id="msg"></div>
  <script>
    'use strict';
    const msg = document.getElementById('msg');
    function render() {
      // The bridge is injected before the page loads; ?. guards the
      // bridge-less case (opening the page in a plain browser)
      msg.textContent = (window.driftlet?.settings || {}).text || 'Hello, Driftlet!';
    }
    render();
    // Apply setting changes from the manager live (no reload needed)
    document.addEventListener('desk-setting-changed', render);
  </script>
</body>
</html>
```

Copy the `hello` folder into `<install dir>\skins\`, click "Refresh" in the manager, then "Load" — the skin appears on your desktop: drag the card to move it; change "Text" on the manager's "Skin Settings" page and the card updates instantly.

Next steps: more control types → chapter 4; system capabilities → chapter 5 (see the command cheat sheet at the top of the chapter).

> **Entry name**: the examples here use the recommended entry `window.driftlet`; `window.__DESK_PP__` found in older skins is the same object under its legacy name, kept forever — no changes needed. An optional wrapper `demos/driftlet.js` (named functions like `Driftlet.getCpuInfo()`) plus `demos/driftlet.d.ts` (editor autocomplete) can be copied into your skin folder.

---

## 2. skin.json Reference

Full example:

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
    "opacity": 1.0
  },
  "permissions": [],
  "settings": []
}
```

The `skin.json` file itself must not exceed **1 MB** (larger files are refused at load time).

### 2.1 Top-Level Fields

| Field | Required | Description |
|------|------|------|
| `id` | Required for packaging/distribution | Unique skin ID; rules below |
| `name_zh` | No (recommended) | Chinese skin name, shown in the manager's list and config panel. The **legacy field name `name` is still accepted** (equivalent alias); filling only `name_zh` or only `name_en` suffices for a single-language skin, see §4.5 |
| `name_en` | No | English skin name: preferred in the English UI; when the Chinese field is missing/empty the UI falls back to it. Symmetric naming with `name_zh`, see §4.5 |
| `entry` | No | Entry HTML file name, default `index.html`; must be a **plain file name** — `..`, `/`, `\`, `:` are not allowed. **Exception: an `http(s)://` URL = a web skin** (the window loads the site page directly, see §2.2) |
| `author` | No | Author, shown on the card and the config panel |
| `version` | No | Version number, e.g. `"1.0.0"`; update packages use it to decide upgrade/downgrade — strongly recommended to always set it |
| `min_host_version` | No | Minimum host version, e.g. `"1.0.5"`; if the host is older, the install wizard warns that "some features may not work" (installation is NOT blocked). Runtime feature detection: see `hostVersion` in §5.1 |
| `description_zh` | No | One-line description (**the legacy field name `description` is still accepted**) |
| `description_en` | No | English description (same selection rules as `name_en`) |
| `window` | No | Window defaults, see §2.2 |
| `permissions` | No | Sensitive capability declarations (13 kinds: `shell` / `system` / `file_system` / `registry` / `clipboard` / `mic` / `control` / `media` / `notify` / `print` / `sys_info` / `network` / `open_link`), see §2.3 |
| `settings` | No | Custom settings declarations, see Chapter 4 |

A skin's unique identifier (skin id) = the **`id` field** of `skin.json`:

- Rules: lowercase letters, digits, dashes; must start with a letter or digit; ≤64 characters (e.g. `controls-demo`); **Windows reserved device names are not allowed** (`con`, `prn`, `aux`, `nul`, `com1`–`com9`, `lpt1`–`lpt9`, including base names with extensions like `con.txt`).
- It is the ownership key for user data — **the same id is treated as the same skin**; an update package (same id, higher version) replaces the files while preserving the user's settings data (window config is stored per id in the global config.json; user values from the "Skin Settings" tab live in `settings.json` in the install folder and are preserved automatically on update — see §8.3).
- **Required** when packaged as `.dskin` for distribution; may be omitted during folder-based development/installation, in which case the system derives one from the folder name.

### 2.2 The window Field

| Field | Type | Default | Description |
|------|------|------|------|
| `width` / `height` | number | 300 / 200 | Initial size in **logical pixels** (DPI scaling is handled by the system) |
| `transparent` | boolean | true | Transparent window background (skin development generally keeps this true) |
| `always_on_top` | boolean | false | Initially always on top. Mutually exclusive with `on_desktop` |
| `on_desktop` | boolean | true | Initially pinned to the desktop layer (still visible when Win+D shows the desktop). Mutually exclusive with `always_on_top` |
| `resizable` | boolean | false | Whether the window edges/corners can initially be dragged to resize (minimum 60×40). While enabled, an animated yellow-and-black striped border hint is shown, and the outer 6px edges are the resize hot zone, taking precedence over `.drag-region` dragging. Users can toggle it anytime on the manager's "Window" tab; before enabling it, the skin should have a responsive layout per §3.3, otherwise content gets clipped as the window shrinks |
| `zoom` | number | 1.0 | Default zoom (0.5 – 2.0): actual window = `width × zoom` × `height × zoom`; content is scaled by the same factor via WebView2 ZoomFactor — **lay the skin out at its base size and the platform handles the overall scaling, no adaptation needed**. Users can adjust it anytime on the manager's "Window" tab |
| `opacity` | number | 1.0 | Initial opacity, 0.1 – 1.0 |
| `refresh_seconds` | number | none | Web skins only (`entry` is a URL): auto-reload the page on an interval (e.g. 300 = every 5 minutes). The site login state lives in the WebView2 cookie jar, so reloads never log the user out |
| `edge_snap` | boolean | false | Initially enable edge snapping: while dragging, the window snaps to screen edges or other skin windows' edges (screen edges win); applies to interactive dragging only. Users can toggle it anytime on the manager's "Window" tab |
| `snap_gap` | number | 0 | Default snap gap (logical pixels, ≤200): the spacing kept between the snapped window and the screen/window edge |

Except for `transparent`, which is fixed by the author, all of the above are **initial defaults** — later changes made by the user in the manager override them and are persisted. All values are normalized at load: width/height clamped to 1–10000 logical pixels, out-of-range/invalid `opacity` falls back into [0.1, 1.0], `zoom` is clamped to [0.5, 2.0], `refresh_seconds` is capped at 24 hours, and `snap_gap` is capped at 200 — an extreme value in a skin package cannot turn the window into an abnormal form (e.g. an invisible topmost full-screen click eater).

**Web skins** (`entry` is an `http(s)://` URL): the window loads the site page directly — cookies/login state persist in the WebView2 user data folder (log in once); the page gets no injected bridge (no `.drag-region` dragging, no host right-click menu, and no backend commands at all — command calls from a remote origin are blocked by the remote-origin guard anyway), while position/size/zoom/opacity remain adjustable on the manager's "Window" tab. In this form the site page fills the whole window and `transparent` is page-defined (transparent parts of the page show through to whatever is below; opaque parts stay as-is — there is no shell to give rounded corners). **When dragging / the right-click menu / bridge capabilities are needed, use the iframe-embedding route instead** (a local shell + `<iframe src>` around the target page, see `demos/web-view` — provided the target site allows framing: no `X-Frame-Options` / `frame-ancestors` restriction; keep `transparent: true` on this route — only the area outside the shell's `border-radius` shows through, which is what makes the corners round).

### 2.3 Permission Declarations (permissions)

Before a skin can call "sensitive capability" backend commands (§5.3), it must declare the corresponding permission at the top level of `skin.json`, otherwise the call is rejected:

```json
"permissions": ["registry", "shell"]
```

| Permission | Risk | Commands unlocked |
|------|------|-----------|
| `shell` | High risk | `run_command` (normal privileges, hidden window) |
| `system` | High risk | `open_external` / `lock_workstation` / `monitor_off` / `sleep` / `power_control` / `empty_recycle_bin` (change system state: open web/mail/Settings links (`open_external` accepts only these three URI schemes and always rejects local paths), lock screen / display off / sleep / shutdown / restart / sign out, empty the Recycle Bin. **Note: `system` has no "launch an exe" channel** — running programs belongs exclusively to `run_command` under the `shell` permission) |
| `file_system` | High risk | `skin_read_any_file` / `skin_write_any_file` / `skin_list_any_dir` / `skin_create_any_dir` / `skin_delete_any_path` (read / write / list / create / delete at arbitrary absolute paths — beyond the skin-folder sandbox, the whole disk is reachable; UNC network paths are always rejected; write/create/delete inside the app's own data directories are refused — four forbidden roots: `skins/`, `config/`, `update/` (the update directory), and the exe's program directory (covering Driftlet.exe itself / WebView2Loader.dll / the uninstaller; in the portable layout it is the parent of the other three roots, redundant but explicit, while in the non-portable fallback layout the four roots are disjoint and each applies independently), judged via `ensure_mutable_any_path` — so a skin cannot rewrite its own skin.json to self-grant permissions or swap the update installer — while read/list stay unrestricted; failures reject with the raw system error) |
| `registry` | Medium risk | `read_registry_value` (read-only) |
| `clipboard` | Medium risk | `read_clipboard_text` / `write_clipboard_text` (reading may expose sensitive content the user just copied) |
| `mic` | Medium risk | `get_mic_spectrum` (microphone input — unlike system loopback, this is real audio capture and privacy-sensitive) |
| `control` | Medium risk | `skin_list_skins` / `skin_get_window_config` / `skin_set_window_config` / `skin_load` / `skin_unload` / `skin_reload` / `skin_hide` / `skin_show` (enumerate installed skins, read/modify any skin's window config, lifecycle and visibility — position, size, placement, lock, etc., other skins included) |
| `media` | Low risk | `get_volume` / `get_media_info` / `get_audio_spectrum` (read volume, now-playing media info, and the system output spectrum) + `set_volume` / `set_mute` / `media_control` / `media_seek` (control volume and media playback/seek — one family of playback controls; reads and control share one permission) |
| `notify` | Low risk | `show_notification` (pop a toast in the Windows notification center — visible annoyance only, no data exposure; split out of `system`) |
| `print` | Low risk | `skin_print` (send this skin window's own document straight to a printer, no dialog; it never leaves the skin sandbox and reads no user data, but it does consume physical paper and can name a device, so the install page still lists it) |
| `sys_info` | Low risk | `get_cpu_info` / `get_gpu_info` / `get_memory_info` / `get_disks_info` / `get_disk_space` / `get_network_info` / `get_os_info` / `get_battery_info` / `get_monitors` / `get_system_theme` / `get_processes` / `get_idle_time` / `get_foreground_window_info` (read-only system and hardware status — including activity information such as the process list, foreground window title, and input idle time) |
| `network` | Low risk | `http_request` (arbitrary public http(s) requests — read responses beyond CORS, custom methods/headers (six-method whitelist and local/private-network blocking in §5.3); the page's restricted `fetch` channel stays ungated) |
| `open_link` | Low risk | `open_external` for http/https targets (opens web links in the default browser — a low-risk lane split out of `system`; `mailto:` / `ms-settings:` targets still require `system` — local paths are always rejected: `open_external` accepts only the URI whitelist (http(s)/mailto/ms-settings)) |

"Risk" is the three-tier grading shown on the install wizard (see below) — display-only; backend enforcement remains a binary "declared / undeclared" check regardless of tier.

Rules:

- **Declare only the permissions you actually use**; unknown names are ignored.
- Settings read/write commands (§5.4), skin-folder file read/write (`skin_read_file` / `skin_write_file` / `skin_list_dir` / `skin_delete_file`), and logging/broadcast need no declaration — the fs sandbox already confines every file operation to the skin's own install folder (absolute paths and `..` rejected, canonicalize containment check, symlink-escape protection, `skin.json`/`settings.json*` read-only protection, and DOS device-name rejection (`CON`/`NUL`/`COM1-9`/`LPT1-9`, with or without an extension)). The old `files` permission has been removed entirely; a leftover `"files"` declaration in an old skin is treated as an unknown name and ignored — harmless. Read-only system info commands (§5.2) fall under the low-risk `sys_info` permission and must be declared; audio and playback-state reads (`get_volume` / `get_media_info` / `get_audio_spectrum`) fall under the low-risk `media` permission (reads and control share it).
- **Permission declarations are visible to users**: when installing/updating a skin, the install wizard lists every declared permission one by one, flagged in three risk tiers — `shell`, `system`, and `file_system` as "High risk" (red warning badge), `registry`, `clipboard`, `mic`, and `control` as "Medium risk" (yellow warning badge), and `media`, `notify`, `print`, `sys_info`, `network`, `open_link` as "Low risk" (blue badge); the removed `files` declaration is silently skipped and not shown. Declaring permissions you don't use lowers users' willingness to install.
- From the user's perspective: a skin declaring `shell` is equivalent to being able to run local programs — state honestly on the release page which permissions the skin uses and what for.

---

## 3. Page Development Conventions

### 3.1 Required Rules

- **The floor for modern CSS = the host's runtime baseline, Chromium 111**: container queries (105+) and color-mix() (111+) are safe to use (the bundled isles skins are built on them); the installer and a startup check keep stale runtimes above the floor. Anything newer than 111 (e.g. the 125+ CSS math functions) needs your own `@supports` fallback.
- **Keep all assets inside the skin folder** and reference them with relative paths (`<img src="bg.png">`). Skins are loaded via the `skin://` custom protocol and cannot access paths outside the folder.
- Never write `skin://` asset references directly — on Windows, WebView2 does not support subresource loading over non-standard protocols and fails with `ERR_UNKNOWN_URL_SCHEME` (at runtime `skin://localhost/...` is rewritten into the `http://skin.localhost/...` form). The absolute form of a reference is `http://skin.localhost/<skin folder name>/<path>` — the first segment is the **on-disk folder name** (not necessarily the skin id: with folder-drop installs the id may be a slugified derivative, and when the two differ, using the id is a guaranteed 404); it hardcodes the folder name into your code and renaming the folder means 404 — **always prefer relative paths**.
- For transparency, set `body { background: transparent }` and paint the background on your own container.
- **The layout must adapt to the window size**: no element may exceed the window's visible area — when the window shrinks, content must scale/reflow with it; neither overflow clipping nor window-level scrollbars are allowed. See §3.3 for how.
- **Do not use `-webkit-app-region: drag`**. Use the `.drag-region` class for draggable areas instead (see §3.2).
- Right-click anywhere on the page is taken over by the app by default (it shows a native menu: "Open Skin Settings / Reload Skin", then a window-behavior quick-toggle section (On top / Disable dragging / Click-through / Resize by dragging / Edge snapping — checkmark = current state), then "Hide Skin / Unload Skin"; WebView2's default menu is disabled). If your skin needs to handle right-click on a specific element (e.g. right-click-to-edit on a card): listen for `contextmenu` and call `preventDefault()` — the bridge checks `defaultPrevented` at the end of the window bubble path, and clicks the skin consumed will not open the host menu. (Hosts on 1.0.1 or earlier lack this contract; fall back to a window capture-phase listener plus `stopPropagation()`.)
- **You can add custom items to that right-click menu** (skin-side `skin_set_menu_items`, no permission needed): after the fixed items your entries appear with a separator (`checked` checkmark state supported), and a selection is delivered back as the `desk-skin-menu-item` DOM event (`e.detail.id`). Rules: ≤8 items; `id` lowercase letters/digits/hyphens/underscores ≤32 and unique within the list; `label_zh`/`label_en` (or single-language `label`) ≤40 chars, at least one non-empty; pass an empty array to clear. Items are removed on unload — re-register after every reload. Reference: `examples/isles-countdown` (right-click quick size-tier switch).
- **Prefer `textContent` for dynamic content**; never splice unescaped strings such as user input or task text into `innerHTML` (reason in §6.3).

### 3.2 Draggable Areas

Add the `.drag-region` class to an element, and the user can drag the window by holding the left mouse button on it:

```html
<div class="drag-region">
  <!-- this empty area drags the window -->
</div>
```

Convention: make the whole shell a drag-region; interactive elements nested inside are unaffected — a press landing on `button` / `input` / `select` / `textarea` / `a` / `label` / `[contenteditable="true"]` automatically skips dragging. Other elements that need exclusive `pointerdown` (e.g. list drag-sorting) should call `e.stopPropagation()` on that element to stop the bubbling.

Note: with border drag-resize (`resizable`) enabled, the outermost 6px of the window is the resize hot zone and takes priority over dragging — pressing an element flush against the edge triggers resizing instead of moving (§2.2).

Also: users can enable "Edge snapping" on the manager's "Window" tab — when a window is dragged near a screen edge or another skin window's edge it aligns automatically (screen edges win; the snap gap is customizable; once snapped, keep dragging past the snap distance to detach). Snapping is done at the app layer; skins need no adaptation.

### 3.3 Size, DPI, and Responsive Layout

- Window size and position in the config are always **logical pixels**; CSS pixels inside the skin match them — no DPI conversion to worry about.
- **The layout must adapt to any window size** — users can change width/height anytime on the manager's "Window" tab, enable `resizable` for free border dragging, or use "Zoom" to scale the whole skin to 50%–200% (done by the platform via WebView2 ZoomFactor; lay the skin out at its base size, no special adaptation needed); a skin must not depend on the default size in `skin.json`. Rules:
  - The shell fills the window: `html, body { height: 100% }`, root container `width/height: 100%`;
  - No element may be hardcoded to a fixed size exceeding `window.width × window.height`;
  - `body { overflow: hidden }` — no window-level scrollbars;
  - Overly tall content must not stretch out of body — either scale it down, or tuck it into its own container with internal scrolling (see below).
- Two compliant paradigms (pick one according to the content's nature):
  1. **Proportional scaling** (clocks, graphics): use `clamp(min, min(Xvw, Yvh), max)` for font sizes/spacing — `min(Xvw, Yvh)` guarantees the content shrinks proportionally whichever of width or height gets smaller, and at the default window the computed value equals the original design value.
  2. **Fill + internal scroll** (panels, lists): panel `height: 100%; overflow: hidden auto`; overly tall content scrolls inside the panel instead of stretching past the window. Reference: `demos/controls-demo`.
- With many fixed blocks, use media queries as a fallback: hide decorative elements in short windows so the core functionality stays intact.
- Self-check: in the manager, shrink the window to half and then double it — content should scale/reflow completely: no clipping, no overflow, no window-level scrollbars.

### 3.4 Network and Security

- A skin window is a full browser (WebView2): `<img>`, `<script src>`, `fetch`, `WebSocket` can all reach external networks; the manager imposes no restrictions.
- The page's origin is `http://skin.localhost` (the rewritten form of the `skin://` protocol on Windows). `fetch`/`XHR` requests to external sites are cross-origin, so **the target server must return CORS allow headers**; tag-based loading (`<img>`/`<script>`) and WebSocket are not subject to CORS.
- Skin pages have no CSP constraints — freedom, but it also means that layer of protection is absent: only load resources and scripts you trust yourself.
- All skins share the same origin (`http://skin.localhost`); the same-origin policy does **not** isolate skins from each other's ordinary resource files. Don't store private data as plain files in the skin folder — user private data should use `password`-type setting items (§4.3), which the platform guarantees will never appear in any page.
- Code in a skin package is **local code that can access the network**. Consider reminding users on your release page: installing a third-party skin is equivalent to installing a small desktop app.

### 3.5 Compatibility Authoring (Progressive Enhancement)

The host's runtime floor is Chromium 111 (§3.1), but older runtimes always exist in the field (an offline machine can't update) — the right posture for a skin is **full fidelity above the floor, readable and usable below it** (degrade, don't collapse). Conventions (the bundled isles skins all follow them — use them as the reference implementation):

- **Declaration order = fallback first, modern second**: write the same CSS property twice — the legacy-syntax fallback first, the modern version after. An old runtime judges the modern declaration invalid → the fallback applies; a new runtime overrides the fallback with the later one → zero behavior change.
- **Container-query units**: a `font-size: clamp(13px, min(4.6vw, 9vh), 22px);` fallback line followed by the `min(4.6cqw, 9cqh)` modern line (the skin card IS the window, so vw/vh ≈ cqw/cqh, off only by the card padding's percent or two).
- **`@container` layout breakpoints**: duplicate the block as an `@media` block with the same condition, placed first (old runtimes ignore @container wholesale; @media approximates it with window width — equivalent in the skin scenario).
- **`color-mix()`**: fall back to a plain variable or a neutral `rgba(128,128,128,x)` gray (works in both light and dark themes); for photo-card scrims use a universal `rgba(0,0,0,x)` black veil.
- **Features newer than the floor** (e.g. the 125+ CSS math functions, new JS APIs): probe with `@supports` or `'X' in window`, or gate on `__DESK_PP__.hostVersion`;
- The degradation target is "layout holds, text readable, core function usable" — not pixel-parity with the new runtime.

### 3.6 Entrance/Exit Effects

**Window-level fade-in/fade-out is provided by the host for every skin — no skin-side adaptation is needed**: fade-in (180 ms) on load/reload, fade-out (150 ms) on hide/unload/Alt+F4, and fade-in again when re-shown after a hide. The fade-in target is the user-configured "Opacity" value (not always 100%). When the system's "reduce motion" (prefers-reduced-motion) is on, the host skips the animation and settles instantly.

A skin may layer its own **content-level** entrance effect on top (e.g. the official Isles skins' `isles-in`: a 3 px rise on the card's child layers — opacity is owned by the host fade, so the skin side no longer brings its own 0→1) — it targets the skin's own containers/children and composes naturally with the host's whole-window fade, without conflict. Rules:

- **Never animate or transition `opacity` / `transform` on `html` or `body`** — both the host fades and the "Opacity" setting write inline styles on `documentElement`, and skin animations/transitions on the root element would fight them (a running CSS animation outranks inline styles and would "push back" the host's fade-out — the window would refuse to disappear). Put content motion on your own container/child selectors (e.g. `.card > *`).
- Use **pure CSS keyframes** for entrance effects (`animation: xx 0.24s ease-out`, no `fill` — the rule value takes over when it ends); don't drive them with JS timers (you can't control page-load timing).
- **Prefer translate/scale for content-level motion; don't stack another layer-wide `opacity: 0 → 1`** — the host already fades the whole window in, and two multiplying opacity ramps double-dim the early phase of the entrance; reserve fades for small local elements if truly needed.
- Respect the system's "reduce motion": wrap your own motion in `@media (prefers-reduced-motion: no-preference)` too (same policy as the host — both sides skip together). Reference implementation: `isles-in` in `examples/shared/base.css`.
- A skin's own entrance animation plays **once, at page load**; the hide→show cycle does not replay it (on re-show only the host's whole-window fade runs). If you want motion on every appearance, drive it from a state change instead of an entrance animation.
- The exit direction cannot be taken over: the fade-out on unload/hide is performed uniformly by the host (the page is destroyed or hidden right afterwards); skins neither need to nor should intercept it.

### 3.7 Performance and Long-Running Skins

A skin is a page that lives on the desktop — written lean, the user never notices it all day; written heavy, every instance burns CPU and memory. Conventions below (all conclusions from on-machine measurement; order-of-magnitude reference: a static skin costs ~50–90MB private memory, a continuously-animated skin can reach 15–30% of one CPU core):

- **Prefer pure CSS animations** (`transform` / `opacity` — they run on the compositor thread); JS-driven rAF animation costs CPU every frame. **Hidden skins are throttled by the host like a browser background tab** (since 1.2.8, via the Settings toggle "pause rendering when hidden", on by default): when a hide lands, the page's `document.visibilityState` flips to `"hidden"`, `visibilitychange` fires, rAF and CSS animations pause, and timers drop to 1/s (to 1/min after ~5 minutes hidden). **Recommended**: pause your animation loops/timers in a `visibilitychange` listener — zero cost while hidden, instant resume (reference: the rAF gate in `examples/isles-clock`). Note that "Freeze" (the tray "Freeze Skins" submenu / the focus-mode "Freeze" tier) is a **different mechanism**: it does not change visibilityState and does not dispatch visibilitychange — it pauses CSS animations, clamps setTimeout/setInterval to a 1 s floor, and drops rAF to ~1 fps, freezing the frame while the window stays on screen. Code that only pauses via visibilitychange will not receive that event while frozen; write it so a slowed timer/animation is also acceptable. Timer/alarm skins: evaluate deadlines against the wall clock (`Date.now`); in the >5-minutes-hidden window, fires can arrive up to ~1 minute late. Users can also disable throttling globally in Settings, in which case `visibilityState` stays `"visible"` again — drive behavior off the event, not off assumptions about the property's value.
- **Debounce/throttle high-frequency events**; never poll `invoke` faster than once per second (the rate-based APIs in §5 are designed around a 1 s baseline — denser polling just wastes IPC); avoid shuttling large objects across the bridge (preprocess and pass small results).
- **Clear timers and listeners you no longer need**: `clearInterval` intervals whose feature is off; unbind `window`/`document` listeners when their elements are removed — leaked callbacks are the classic cause of long-run memory AND CPU growth.
- **Downscale images to their display size** (decoding a 4K image for a 200 px card wastes megabytes); lazy-load anything below the first viewport.
- **Optional self-refresh for long runs (recommended)**: a WebView accumulates memory over days. A skin may call `location.reload()` at a moment when its own state is safe, returning to a clean baseline — the page reloads normally and the host-baked entrance fade (`deskFadeIn`, §3.6) replays automatically, so the user just sees an ordinary fade-in. **Only you know when reloading is safe**: timers avoid the approach of their deadline, pollers refresh right after persisting data, media skins reload only when idle; persist any in-flight user input first (to `settings` or a sandbox file). Default recommended cadence: **self-refresh every 24 hours for continuously-running skins; every 12 hours for heavy JS/WebGL skins (large models/textures); static or low-frequency skins may skip it entirely** (their memory does not grow). Web skins can also use the declarative `refresh_seconds` in `skin.json` (§2); local skins have no declarative switch — the self-refresh line lives in your page. **Reference implementation**: all six bundled isles skins have it wired in (`Isles.selfRefresh` in `examples/shared/base.js`, 24 h each — five stateless skins refresh unconditionally; the timer refreshes only when idle and defers while a timer is running, see `examples/isles-timer`).

---

## 4. Custom Settings (settings)

Declare a `settings` array in `skin.json` and the manager's "Skin Settings" tab auto-generates controls from the declarations; values are persisted and readable in real time while the skin runs. **Two machine-enforced rules** (both rejected with a message at install/pack time): the array is capped at **200** entries, and every `key` must be unique within the skin.

```json
"settings": [
  { "key": "title", "type": "text", "label_en": "Title", "group_en": "Text",
    "description_en": "Title shown at the top", "default": "Hello" },
  { "key": "accent_color", "type": "palette", "label_en": "Accent color", "group_en": "Appearance",
    "default": "#ff3333" }
]
```

### 4.1 Common Setting Item Fields

| Field | Required | Description |
|------|------|------|
| `key` | Yes | Unique identifier (unique within the skin; it is the persistence key — duplicate keys are rejected by the install/pack-time validation) |
| `type` | Yes | Control type, see §4.2 |
| `label_zh` | No | Control title; `key` is shown if omitted (**the legacy field name `label` is still accepted**) |
| `label_en` | No | English control title (preferred in the English UI; falls back to `label_zh` when missing — a single-language skin fills just one, see §4.5) |
| `description_zh` | No | Help text shown below the control (**the legacy field name `description` is still accepted**) |
| `description_en` | No | English help text (same selection rules as `label_en`) |
| `group_zh` | No | Group name; controls of the same group are collected into one card; groups are ordered by first appearance; unspecified ones go into an untitled card (**the legacy field name `group` is still accepted**) |
| `group_en` | No | English group name (same selection rules as `label_en`) |
| `default` | No | Default value; if omitted, a per-type fallback applies (false / 0 / "" / first option) |
| `filters` | No | `file` control only: allowed extension list (no dots, e.g. `["png","jpg"]`); omitted/empty = unfiltered; backend whitelists to lowercase alphanumerics |

### 4.2 Control Types (24 Total)

| type | Control | Value format | Type-specific fields / notes |
|------|------|--------|------------------|
| `text` | Short text input | `"string"` | ≤256 characters |
| `longtext` | Long text input | `"string"` | Multiline, ≤4000 characters |
| `number` | Number input | `number` | `min` / `max` / `step` |
| `slider` | Slider | `number` | `min` / `max` / `step`, defaults 0/100/1 |
| `stepper` | Number stepper | `number` | `min` / `max` / `step`, unbounded/1 by default; −/+ buttons step the value (**hold to repeat**), the button is disabled at its bound; the value itself is **typed directly** — commit on blur or Enter, out-of-range input is clamped to the bound, unparsable input reverts and saves nothing |
| `boolean` | Toggle switch | `true / false` | |
| `select` | Dropdown | `"a"` | Requires `options` |
| `radio` | Mutually-exclusive switch group | `"a"` | Requires `options`; only one per group |
| `multiselect` | Multi-select switch group | `["a","b"]` | Requires `options`; value is a subset |
| `weekdays` | Weekday picker | `["mon","wed"]` | Fixed Monday–Sunday multi-select |
| `time` | Time picker (24h) | `"HH:MM"` or `"HH:MM:SS"` | Second precision |
| `date` | Date picker | `"YYYY-MM-DD"` | |
| `datetime` | Date-time picker | `"YYYY-MM-DD HH:MM:SS"` | Second precision; empty string = unset; for countdown-target-style scenarios |
| `password` | Password input | `"string"` | Masked display (with show/hide toggle), ≤256 characters, good for API keys. **The value is never injected into pages**; see §4.3 for how to read it |
| `timerange` | Time range | `{ "start": "YYYY-MM-DD HH:MM:SS", "end": "..." }` | Second precision; empty string = unset |
| `palette` | Color palette | `"#rrggbb"` or `"#rrggbbaa"` | Preset colors + custom color picking + opacity slider; `options` can customize the preset colors (values must be `#hex` — invalid values are filtered out by the manager and not rendered) |
| `font` | Font picker | `"Microsoft YaHei UI"` | Enumerates installed system fonts; empty string = default |
| `file` | File picker | `"D:\\pics\\cat.png"` | Manager-hosted system dialog; value is an absolute path (≤1024 chars), empty string = unset; `filters` restricts extensions (no dots); the skin can reference the file via the `file_system` permission's `__fs__` endpoint (§5.3) |
| `directory` | Folder picker | `"D:\\data"` | Same, picking a folder; `filters` ignored |
| `gpu_adapter` | GPU adapter picker | `"0x0001A2B3_0x0000F0E1"` | The manager enumerates the machine's GPUs at render time to build the dropdown (model name + integrated/discrete tag); value = LUID string (the stable identity — enumeration order/index can shift and names can repeat), empty = first (auto); skins match exactly via the `luid` field on `get_gpu_info` entries, falling back to the first adapter on mismatch; when the stored value no longer matches (adapter removed/disabled, or a driver update changed its LUID) the dropdown keeps the row labeled "Unavailable adapter (LUID)" — it disappears once you pick a valid one |
| `printer` | Printer picker | `"HP LaserJet M110w"` | The manager enumerates the machine's printers at render time (name + default/offline tag); value = the **printer name** — the same shape as `skin_print`'s `printer` argument, so pass it straight through; empty = don't name one, use the system default. If the printer is removed or renamed the dropdown keeps the row tagged "no longer installed", and printing with it reports `printer_unavailable` (it never silently picks another device) |
| `tasklist` | Task list | `["item 1","item 2"]` | Users freely add/remove/edit |
| `todolist` | To-do task list | `[{ "text": "...", "done": true }]` | Task rows with checkboxes; max 500 items, 200 characters per item (silently truncated beyond) |
| `datetasklist` | Dated task list | `[{ "time": "YYYY-MM-DD HH:MM:SS", "text": "..." }]` | Each item carries a date-time; time may be empty |

`options` structure: `[{ "value": "a", "label_zh": "Display name" }]`; `label_zh` may be omitted (falls back to showing `value`; **the legacy field name `label` is still accepted**); add `label_en` for the English UI to follow (see §4.5).

### 4.3 Reading Settings in a Skin

Initial values are injected into `window.__DESK_PP__.settings` before the page loads (a key → value object):

```js
const settings = window.__DESK_PP__?.settings || {};
document.body.style.color = settings.accent_color || '#ff3333';
```

When the user changes settings in the manager, a `desk-setting-changed` event is dispatched in real time (no skin reload needed):

```js
document.addEventListener('desk-setting-changed', (e) => {
  const { key, value } = e.detail;
  // __DESK_PP__.settings[key] is already synced to the new value — just re-apply
  applySettings();
});
```

**The `password`-type special case (important)**: all skins share the same page origin, so values baked into the HTML in `__DESK_PP__.settings` could theoretically be read by other skins (§6.1). Therefore **password-type keys in the `settings` object are always empty strings at serve time**; the real value can only be fetched per window identity via the `skin_get_setting` command (§5.4). Runtime note: when the user saves that setting from the manager, the real value is eval-synced into the skin's own window's `settings` (the same trust domain — that window could already read it via `skin_get_setting`, so no privilege is crossed). Skins must still always read via `skin_get_setting` and never trust the baked copy:

```js
let apiKey = '';
// read once at startup
if (window.__DESK_PP__?.invoke) {
  apiKey = await window.__DESK_PP__.invoke('skin_get_setting', { key: 'api_key' }) || '';
}
// after the user edits in the manager, desk-setting-changed still carries the new value (the event is only sent to this skin's own window)
document.addEventListener('desk-setting-changed', (e) => {
  if (e.detail.key === 'api_key') apiKey = e.detail.value;
});
```

Recommended practice:

- Read `settings` once at startup and apply it; then listen to the event for incremental updates. Without listening you would still get new values on the next reload, but the experience is worse.
- Defend against missing values (`??` defaults): configs saved before a new setting item was added may have no value for it.
- A value's type always matches the `type` you declared (the backend validates and rejects invalid values), but **after you change a type, old persisted values are discarded and fall back to the default**.

### 4.4 Writing Settings in a Skin (skin_set_setting)

A skin can also actively write its own setting values — it reads/writes **the same file** as the manager's "Skin Settings" tab (`settings.json` in the skin folder), which suits data that "both the skin and the manager can edit", like task lists and countdown targets:

```js
await window.__DESK_PP__.invoke('skin_set_setting', {
  key: 'tasks',
  value: [{ text: 'Write the weekly report', done: false }, { text: 'Water the plants', done: true }],
});
```

Contract:

- Only keys **declared in your own skin.json `settings`** can be written; undeclared keys are rejected (this prevents abusing the settings file as arbitrary storage).
- Values go through exactly the same validation and normalization as in the manager, per the declared `type` (overlong values truncated, invalid values error out).
- No `permissions` declaration needed: the caller identity comes from the window itself — a skin cannot impersonate another skin, nor touch other skins' settings files.
- After a successful write: if the manager's config panel is open, the corresponding control refreshes in place; `__DESK_PP__.settings[key]` is silently synced to the new value, but `desk-setting-changed` is **not** dispatched back to you (you just wrote the value yourself — echoing the event would easily loop). Changes made on the manager side are still pushed to you via `desk-setting-changed`.
- When the skin and the manager edit the same key at the same time, last write wins (single-value granularity); different keys don't interfere.

### 4.5 Skin Text Language (Single-Language and Bilingual)

The manager UI supports switching between Chinese and English, but the skin name, description, and the strings in the settings schema (group names, control titles, descriptions, option display names) are provided by the skin author — the manager does not machine-translate them. The text fields use **symmetric Chinese/English naming** (`name_zh` / `name_en`, `label_zh` / `label_en`, `group_zh` / `group_en`, `description_zh` / `description_en`), and there is exactly one rule: **the UI language's field is preferred; when it's missing (absent or empty), the other language is the fallback**.

- **Single-language skin (most skins)**: fill in just one language — Chinese creators fill the `*_zh` fields, English creators fill the `*_en` fields, **no declaration needed**. The manager shows the language you provided under either UI language.
- **Bilingual skin**: fill in both languages and the display follows the manager's UI language; **if a field is left empty, that spot falls back to the other language** — translating only part of them is fine.
- There is **no `bilingual` switch or similar declaration**: every field combination is valid, and there is no "filled it in but it got ignored" trap.
- The legacy unsuffixed field names (`name` / `description` / `label` / `group` / option `label`) are **still accepted** (the manager parses them as equivalent aliases — zero migration for existing skins); just don't write **both** names for the same slot (that parses as a duplicate-field error). A skin that reads `skin.json` itself via `fetch()` sees the raw file, which may use either naming — the reference implementation falls back with `v.label_zh ?? v.label` (`demos/controls-demo`).
- Bilingual-capable fields: the top-level skin name and description (`name_zh`/`name_en`, `description_zh`/`description_en`), plus the four kinds in the settings schema (control title, control description, group name, option display name); **values** like `default` do not participate in bilingual (values are data, passed to the skin as-is).
- Group cards are merged by the display string of the current language: if a group's `group_zh` has a `group_en`, set it for **all** controls in that group, otherwise the English UI splits them into two cards.

```json
{
  "name_zh": "我的皮肤",
  "name_en": "My Skin",
  "settings": [
    { "key": "title", "type": "text",
      "label_zh": "标题", "label_en": "Title",
      "group_zh": "文本", "group_en": "Text",
      "description_zh": "显示在顶部的标题", "description_en": "Title shown at the top",
      "default": "Hello" }
  ]
}
```

Note: the skin name/description and the `*_zh` / `*_en` fields only control the strings of the **manager's config panel** — the language of the skin's **own page** is up to the skin. To make the page follow the manager's language: read `__DESK_PP__.language` initially (baked in before the page loads, no race) and listen for the `desk-language-changed` event to re-render:

```js
function currentLang() {
  return window.__DESK_PP__?.language === 'en' ? 'en' : 'zh-CN';
}
function render() { /* render UI strings per currentLang() */ }
render();
document.addEventListener('desk-language-changed', () => {
  render();  // __DESK_PP__.language is already synced (same as e.detail.language)
});
```

Not listening is harmless — the bridge bakes the new language on the next reload anyway. See `demos/controls-demo` (§10) for a complete reference implementation.

---

## 5. Bridge API (window.driftlet)

Injected by the app before the page loads; ready to use when skin scripts run. The recommended entry is `window.driftlet`; `window.__DESK_PP__` is the same object under its legacy name, kept forever — older skins need no changes.

**Command cheat sheet** (full contracts in §5.2–§5.4; the optional wrapper `demos/driftlet.js` turns commands into named functions like `Driftlet.getCpuInfo()`, with `driftlet.d.ts` for editor autocomplete):

| Command | Permission | Purpose |
|------|------|------|
| `get_cpu_info` / `get_gpu_info` / `get_memory_info` | `sys_info` | CPU / GPU / memory |
| `get_disks_info` / `get_disk_space` | `sys_info` | Disk list / space of a volume |
| `get_network_info` | `sys_info` | Adapter rates and local IPs |
| `get_audio_spectrum` | `media` | System loopback spectrum |
| `get_os_info` / `get_processes` | `sys_info` | OS info / process list |
| `get_volume` / `get_media_info` | `media` | Volume read / now playing |
| `get_battery_info` / `get_idle_time` | `sys_info` | Battery / input idle time |
| `get_foreground_window_info` / `get_monitors` | `sys_info` | Foreground window / monitors |
| `get_system_theme` | `sys_info` | Windows system light/dark theme (`"light"` / `"dark"`) |
| `skin_read_file` / `skin_write_file` / `skin_list_dir` / `skin_delete_file` | — | Skin-folder file I/O (sandboxed) |
| `skin_get_setting` / `skin_set_setting` | — | Read / write your own declared settings |
| `skin_set_menu_items` | — | Register custom items on your own right-click menu (≤8, checked state, `desk-skin-menu-item` event, §3.2) |
| `skin_log` | — | Send an explicit host-log message (console output is forwarded automatically, §5.4) |
| `skin_hide` / `skin_show` | self: free / `control` (others) | Hide / show a skin window (omit id = self) |
| `skin_broadcast` | — | Inter-skin event broadcast (`desk-skin-message`, reaches all loaded skins incl. self) |
| `http_request` | `network` | Arbitrary HTTP request (read responses beyond CORS; the page's restricted fetch stays ungated) |
| `read_registry_value` | `registry` | Registry read-only |
| `run_command` | `shell` | Run a command (normal privileges, hidden window) |
| `open_external` | http(s): `open_link` or `system`; others: `system` | Open an external target — URI whitelist (http(s)/mailto/ms-settings); local paths are always rejected |
| `show_notification` | `notify` | Toast notification |
| `skin_print` | `print` | Silent print of this skin's own document (no dialog; paper, printer and copies configurable) |
| `lock_workstation` / `monitor_off` / `sleep` / `power_control` / `empty_recycle_bin` | `system` | Lock screen / display off / sleep / shutdown·restart·sign out / empty Recycle Bin |
| `set_volume` / `set_mute` / `media_control` / `media_seek` | `media` | Volume / mute / media transport / media seek |
| `read_clipboard_text` / `write_clipboard_text` | `clipboard` | Clipboard read / write |
| `get_mic_spectrum` | `mic` | Microphone spectrum |
| `skin_read_any_file` / `skin_write_any_file` / `skin_list_any_dir` / `skin_create_any_dir` / `skin_delete_any_path` | `file_system` | Arbitrary-path file read / write / list / mkdir / delete (high risk) |
| `skin_list_skins` | `control` | Enumerate installed skins (id/name_zh/name_en/version/author/loaded/hidden) |
| `skin_get_window_config` / `skin_set_window_config` | self: free / `control` (others) | Read / modify a skin's window config (omit id = self) |
| `skin_load` / `skin_unload` / `skin_reload` | self: free / `control` (others) | Load / unload / reload a skin (omit id = self) |

### 5.1 Bridge Members

| Member | Type | Description |
|------|------|------|
| `settings` | object | Currently effective setting values (key → value); `password`-type keys are always empty strings at serve time (after a manager-side save the real value is synced into this window — always read via `skin_get_setting`), see §4.3 |
| `invoke(cmd, args?)` | function | Calls a backend command; returns a Promise (rejects on failure with a readable error message) |
| `language` | string | The manager UI language (`"zh-CN"` / `"en"`); updated in real time when the manager switches language, with a `desk-language-changed` event dispatched (`e.detail.language`) — usage in §4.5 |
| `theme` | string | The manager's current theme (`"light"` / `"dark"`; `auto` is resolved by the backend into a concrete value); updated in real time when the manager switches theme, with a `desk-theme-changed` event dispatched (`e.detail.theme`) — skins can follow day/night palettes with it |
| `hostVersion` | string | Host version (e.g. `"1.0.6"`); for feature detection — when you rely on commands/controls introduced in a newer version, compare numeric segments and degrade gracefully |
| `positionLocked` | boolean | Position lock state (used internally by the bridge; read-only reference) |
| `resizable` | boolean | Border resize switch state (used internally by the bridge; read-only reference) |
| `setOpacity(v)` / `setResizable(on)` | function | Used internally by the bridge; skins must not call them directly |

**Defensive style**: when debugging the page in a plain browser the bridge doesn't exist (§7.2), so all `__DESK_PP__` access should use optional chaining:

```js
const settings = window.__DESK_PP__?.settings || {};
const cpu = window.__DESK_PP__?.invoke ? await window.__DESK_PP__.invoke('get_cpu_info') : null;
```

The public commands a skin can call fall into three groups: §5.2 system info (read-only, low-risk `sys_info` / `media`), §5.3 sensitive capabilities (require `permissions` declarations), §5.4 permission-free commands (settings read/write, logging, visibility, broadcast). All other commands are unreachable (§5.5).

### 5.2 System Info (Read-Only) — Low-Risk Permissions `sys_info` / `media`

Every command in this section is read-only and changes no system state, gated by two low-risk permissions (an undeclared call rejects with e.g. `Skin 'my-skin' has not declared the 'sys_info' permission` — the actual message follows the manager's UI language):

- **`sys_info`**: every command in this section except the three below — hardware and system status (including activity information such as the process list, foreground window title, and input idle time);
- **`media`**: `get_audio_spectrum`, `get_volume`, and `get_media_info` — audio and playback-state reads (same permission as the media control commands in §5.3: reads and control share it, both low risk).

**Rate-type readings (CPU/GPU usage, disk/network speed) = the delta between two samples; the first call returns 0 (baseline)** — poll once per second; don't call just once.

#### `get_cpu_info`

```js
const [cpu] = await window.__DESK_PP__.invoke('get_cpu_info');
// {
//   name: "Intel(R) Core(TM) i7-12700",
//   physical_cores: 12,        // physical core count
//   logical_cores: 20,         // logical thread count
//   frequency_mhz: 4800,       // current frequency (MHz, same reading as Task Manager's "Speed"; may exceed base clock under turbo)
//   usage: 23.5,               // total usage %
//   usage_per_core: [10.1, ...] // per-thread usage %
// }
```

Returns an array (reserved for multi-socket CPUs; always 1 entry on ordinary machines).

#### `get_gpu_info`

```js
const gpus = await window.__DESK_PP__.invoke('get_gpu_info');
// [{
//   name: "NVIDIA GeForce RTX 3060",
//   luid: "0x0001A2B3_0x0000F0E1",  // adapter LUID (the stable identifier — the value of the gpu_adapter control)
//   gpu_type: "discrete",          // adapter type: "discrete" | "integrated"
//   usage: 12.0,               // usage % (summed across engines, capped at 100)
//   vram_total: 12884901888,   // VRAM total (bytes): discrete = dedicated, integrated = shared system memory
//   vram_used: 4294967296,
//   vram_usage_pct: 33.3
// }]
```

Multiple GPUs return multiple entries; for integrated GPUs (unified memory) VRAM total/used are reported as shared system memory — "dedicated + shared" can exceed physical RAM, so it is not used as the accounting basis.

#### `get_memory_info`

```js
const mem = await window.__DESK_PP__.invoke('get_memory_info');
// {
//   ram:    { total, used, free, usage_pct, free_pct },  // physical memory
//   swap:   { total, used, free, usage_pct, free_pct },  // page file (paged pool)
//   commit: { total, used, free, usage_pct, free_pct }   // virtual memory (committed)
// }
// all sizes in bytes; percentages 0–100; commit is Windows-only (null elsewhere)
```

For virtual memory usage, read `commit`: Task Manager's "Committed xx/yy GB" — used = committed bytes, total = commit limit (RAM + page file − system reserve). `swap` is only the spill written to the page file and often stays 0 when RAM is plentiful.

#### `get_disks_info`

```js
const disks = await window.__DESK_PP__.invoke('get_disks_info');
// [{
//   name: "System", mount_point: "C:\\", fs: "NTFS",
//   total: 512110190592, used: 256060604416, free: 256049586176,
//   usage_pct: 50.0,
//   read_bps: 1048576, write_bps: 0   // current read/write speed (bytes/sec)
// }]
```

One entry per mount point; speeds are only provided for drive-letter mount points (`C:` etc.) — other mount kinds report 0.

#### `get_disk_space`

Space of a given drive letter or path (the volume containing that path):

```js
const c = await window.__DESK_PP__.invoke('get_disk_space', { path: 'C:' });
// { total, used, free, usage_pct, free_pct }  // bytes + percentages
// path can also be a path like "D:\\data"; rejects when no matching volume is found
```

#### `get_network_info`

```js
const net = await window.__DESK_PP__.invoke('get_network_info');
// {
//   adapters: [{
//     name: "Ethernet",
//     ips: ["192.168.1.10"],   // IPs of this adapter (loopback and IPv6 link-local excluded)
//     mac: "AA:BB:CC:DD:EE:FF",
//     upload_bps: 10240, download_bps: 204800  // bytes/sec (0 on first call)
//   }],
//   local_ips: ["192.168.1.10", ...]      // all IPs of this machine (deduplicated, same filtering)
// }
```

#### `get_audio_spectrum` (`media`)

Real-time spectrum of the sound the system is playing (WASAPI loopback capture, no microphone needed). The first call starts the capture thread automatically; after polling stops for about 30 seconds the audio device is released, and polling again restarts it:

```js
const { bands, peak } = await window.__DESK_PP__.invoke('get_audio_spectrum', { bands: 32 });
// bands: [0.12, 0.85, ...]  // energy per band 0–1, logarithmically distributed 30Hz–16kHz; the bands param defaults to 32, clamped to 1–64
// peak: 0.42                // instantaneous peak volume 0–1
```

Rejects when there is no audio device or capture fails (recovers automatically afterwards). For a volume bar, poll with a 30–50ms timer or `requestAnimationFrame`.

#### `get_os_info`

```js
const os = await window.__DESK_PP__.invoke('get_os_info');
// {
//   os_name: "Windows 11 Pro", os_version: "11 (22631)", build: 22631,
//   is_windows_11: true, host_name: "DESKTOP-ABC", user_name: "you",
//   uptime_secs: 86400
// }
```

`os_name` is the product name (registry ProductName); `os_version` follows the `"{major} ({build})"` format.

#### `get_processes`

```js
const top = await window.__DESK_PP__.invoke('get_processes', { sort: 'cpu', limit: 10 });
// {
//   total: 217,                          // total process count
//   processes: [{ pid: 1234, name: "chrome.exe", cpu: 12.3, memory_bytes: 524288000 }]
// }
```

`sort`: `"cpu"` (default) / `"memory"` (any other value falls back to `"cpu"`); `limit` defaults to 10, clamped to 1–100. `cpu` is a whole-machine percentage 0–100 (100 = all cores fully busy, same accounting as Task Manager), **the first call returns 0 (baseline)**.

#### `get_volume` (`media`)

```js
const v = await window.__DESK_PP__.invoke('get_volume');
// { volume_pct: 100.0, muted: false }   // system master volume and mute state
```

#### `get_media_info` (`media`)

The media currently playing (SMTC — most players such as NetEase Cloud Music, QQ Music, Spotify, and browser videos integrate with it). **Returns `null` when there is no playback session (not an error)**:

```js
const m = await window.__DESK_PP__.invoke('get_media_info');
// null, or:
// {
//   title: "Song title", artist: "Artist", album: "Album",
//   status: "playing",                  // playing | paused | stopped
//   position_secs: 42.5, duration_secs: 231.0,
//   seekable: true,                     // source supports position seeking (otherwise the progress bar stays read-only)
//   cover_base64: "<image base64>",     // cover art; null when the source app doesn't provide one
//   cover_mime: "image/jpeg"            // cover format (sniffed from content); null when unrecognized
// }
```

Fields the player didn't report are empty strings; progress may likewise be 0. `position_secs` is advanced by the backend during playback (last-reported snapshot + time since that report × playback rate, then clamped to [0, duration]) — each call returns a current estimate, so plain polling drives a progress bar. **Session picking = enumerate + prefer** (playing > has progress > has metadata), not what Windows considers the "current" session — in multi-session scenarios (e.g. a browser plus NetEase Cloud Music) you get the real one.

**Progress-bar seeking** (`media` permission, `media_seek`): positions by absolute seconds (input clamped to 0–86400 s, non-finite values become 0); when `seekable` is false (media-center-style controls often disable seeking) it returns `false` — not an error — so a skin should keep the progress bar read-only in that case:

```js
const ok = await window.__DESK_PP__.invoke('media_seek', { positionSecs: 120.5 });
// true = seeked; false = the source doesn't support seeking (keep the bar read-only)
```

#### `get_battery_info`

```js
const b = await window.__DESK_PP__.invoke('get_battery_info');
// {
//   has_battery: true,      // false on desktops; the other fields are meaningless then
//   ac_online: true,        // AC power connected
//   charging: false,
//   percent: 85,            // null when unknown
//   secs_remaining: 7200    // null when unknown (common while charging)
// }
```

#### `get_idle_time`

Milliseconds since the user's last keyboard/mouse input:

```js
const idleMs = await window.__DESK_PP__.invoke('get_idle_time'); // 45230 = 45.2 seconds idle
```

#### `get_foreground_window_info`

The current foreground window (what the user is using); returns `null` in the rare cases where there is no foreground window:

```js
const w = await window.__DESK_PP__.invoke('get_foreground_window_info');
// { title: "Document - Word", pid: 12345, process_name: "WINWORD.EXE" }
```

`title` is capped at 511 characters (truncated beyond that); `process_name` is an empty string when it can't be determined (e.g. protected processes without sufficient privileges).

#### `get_monitors`

```js
const ms = await window.__DESK_PP__.invoke('get_monitors');
// [{
//   name: "\\\\.\\DISPLAY1",
//   rect:      { x: 0, y: 0, width: 1920, height: 1080 },  // physical pixels
//   work_area: { x: 0, y: 0, width: 1920, height: 1040 },  // excluding the taskbar
//   is_primary: true,
//   scale_factor: 1.25        // DPI scaling (1.25 = 125%)
// }]
```

Note that rect/work_area are **physical pixels**, differing from the logical pixels used in window config by a scale_factor. A secondary monitor's `rect.x/y` can be negative (virtual coordinates left of / above the primary monitor).

#### `get_system_theme`

Detects the **Windows system-wide** light/dark theme (the `AppsUseLightTheme` registry value under `HKCU\…\Themes\Personalize`):

```js
const sysTheme = await window.__DESK_PP__.invoke('get_system_theme');  // "light" / "dark"
```

- Distinct from the bridge's `theme` member (the **manager's** theme, which may not follow the system): use this to follow the Windows setting, and `theme` to follow the manager UI;
- Read-only query with no change notifications — call it when needed, or refresh on a timer / `visibilitychange`.

### 5.3 Sensitive Capabilities (Require permissions in skin.json)

See §2.3 for how to declare. Undeclared calls reject with an error like `Skin 'my-skin' has not declared the 'shell' permission`.

#### File Read/Write (No Permission Needed) — Limited to the Skin's Own Folder

These four commands used to require the `files` permission; the sandbox already confines their operations to the skin's own folder (see the limits below), so the declaration has been dropped.

```js
// write text (subdirectories are created automatically)
await window.__DESK_PP__.invoke('skin_write_file', { path: 'data/cache.json', data: JSON.stringify(obj) });
// read text (must be valid UTF-8, otherwise rejects)
const text = await window.__DESK_PP__.invoke('skin_read_file', { path: 'data/cache.json' });
// read binary → base64; write binary ← base64
const b64 = await window.__DESK_PP__.invoke('skin_read_file', { path: 'img.bin', binary: true });
await window.__DESK_PP__.invoke('skin_write_file', { path: 'img.bin', data: b64, binary: true });
// list a directory (path defaults to the skin root)
const entries = await window.__DESK_PP__.invoke('skin_list_dir', { path: 'data' });
// [{ name: "cache.json", is_dir: false, size: 123 }]
// delete a file (files only; cannot delete directories)
await window.__DESK_PP__.invoke('skin_delete_file', { path: 'data/cache.json' });
```

**The text channel is always UTF-8 (no BOM)**: writes store your JS string as UTF-8 bytes; reads decode strictly as UTF-8 and reject anything that isn't valid UTF-8 (typically GBK/ANSI-encoded files) with a "not a text file" error. Watch out when exchanging text files with external tools — many Windows tools (PowerShell 5.1's `Get-Content`/`Set-Content` default encoding, legacy Notepad, batch scripts) interpret **BOM-less text as ANSI/GBK**, garbling non-ASCII text. Practical advice:

- Files your skin writes and reads itself: nothing to do — UTF-8 round-trips losslessly;
- Export files meant for legacy tools: prepend `\uFEFF` (a BOM) so they detect UTF-8 (`skin_write_file` writes it verbatim; strip it on read-back with `text.replace(/^\uFEFF/, '')` before `JSON.parse`);
- Reading GBK files produced externally: the text channel rejects them — use `binary: true` and transcode the base64 yourself.

Limits:

- `path` is always relative to the skin folder: absolute paths, `..`, path segments containing colons, and symlink escapes are rejected;
- read ≤ 32MB, write ≤ 16MB;
- `skin.json` and `settings.json` (including `.bak` / `.tmp`) are managed by the app — readable, but writing and deleting are forbidden (only these four files directly under the skin root; same-named files in subdirectories are unrestricted);
- good for storing the skin's own cache/data; the skin folder is deleted along with the skin — don't use it as a persistent store.

#### Registry Read-Only (Permission `registry`)

```js
const v = await window.__DESK_PP__.invoke('read_registry_value', {
  root: 'HKCU', path: 'Environment', name: 'TEMP'
});
// { kind: "expand_string", value: "%USERPROFILE%\\AppData\\Local\\Temp" }
```

- `root`: `HKCU` / `HKLM` / `HKCR` / `HKU` (full names like `HKEY_CURRENT_USER` are also accepted);
- `kind`: `string` / `expand_string` / `multi_string` (value is an array) / `dword` / `qword` / `binary` (value is base64); `qword` is returned as a JSON number and loses precision beyond 2^53 (rare in practice);
- read-only interface, no writing. Rejects when the key or value doesn't exist.

#### Running Commands (Permission `shell`)

Executes with normal privileges (inheriting the app's own privileges, no elevation) and a hidden window, waits for completion, and returns the output:

```js
const r = await window.__DESK_PP__.invoke('run_command', {
  command: 'cmd', args: ['/c', 'ipconfig'], timeoutMs: 10000
});
// { code: 0, stdout: "...", stderr: "" }
```

- `timeoutMs`: default 30000, clamped to 100–120000 (milliseconds, decimals are rounded); on timeout the process is killed and the call rejects;
- `stdout` / `stderr` are each truncated at 1MB (truncation does not stop the command from finishing normally); GBK output on Chinese Windows is transcoded automatically;
- `code` is the process exit code (it can be negative for abnormal exits, e.g. -1073741819 = 0xC0000005);
- launch failures (command not found, etc.) reject;
- suited for one-shot query commands; processes needing interaction don't work; grandchild processes of long-running processes may not be cleaned up by the timeout, and output can be incomplete while a grandchild holds the output pipes — use with care.

#### System Volume & Media Control (Permission `media`, Low Risk)

The three read commands (`get_volume` / `get_media_info` / `get_audio_spectrum`, see §5.2) and the control commands in this section share the single `media` permission — reads and control alike:

```js
await window.__DESK_PP__.invoke('set_volume', { volumePct: 60 });  // 0–100, out-of-range values are clamped (media)
await window.__DESK_PP__.invoke('set_mute', { muted: true });

const ok = await window.__DESK_PP__.invoke('media_control', { action: 'play_pause' });  // media
// action: play | pause | play_pause | next | previous
// returns a boolean: whether the target player accepted the action; rejects when there is no playback session
```

#### Clipboard (Permission `clipboard`)

```js
const text = await window.__DESK_PP__.invoke('read_clipboard_text');
await window.__DESK_PP__.invoke('write_clipboard_text', { text: 'hello' });
```

Text only. What you read is the user's current clipboard — it may contain sensitive content they just copied, so only call it when you genuinely need it; that's also why it requires its own permission.

#### Opening Links (http(s): `open_link` Low Risk or `system`; other URI targets: `system` High Risk)

Opens with the system default program (browser / mail client / the system Settings app). **Tiered gating**: when the target is an `http(s)://` web link, declaring either `open_link` (low risk) or `system` (high risk) suffices; `mailto:` and `ms-settings:` targets require `system` (high risk) — `system` itself is unaffected (all targets remain available to it):

```js
await window.__DESK_PP__.invoke('open_external', { target: 'https://example.com' });
```

Only the three-scheme URI whitelist is allowed: `http(s)://`, `mailto:`, and `ms-settings:` (Windows Settings-page URIs, e.g. `ms-settings:display` — handled by the system Settings app, no code-execution surface). Everything else is always rejected — local absolute paths, relative paths, UNC paths, and other schemes such as `file:` / `javascript:` — with a uniform `InvalidTarget` error; failed opens (missing page, no handler) return `OpenFailed` without distinguishing the cause.

**The local-path face has been removed entirely**: `open_external` no longer accepts any local path — defending ShellExecute on local files with an executable-extension blacklist was negative enumeration (the list never kept up with the execution surface and was once bypassed via trailing dots/spaces); a URI whitelist removes the whole surface. Skins that genuinely need to open local files should use `run_command` under the `shell` permission (high risk, shown on the install page).

#### System Notifications (Permission `notify`, Low Risk)

Pops a Windows toast notification (visible in the Action Center, shown as coming from Driftlet):

```js
await window.__DESK_PP__.invoke('show_notification', { title: 'Reminder', body: 'Time to drink some water' });
```

- `title` ≤ 64 characters, `body` ≤ 256 characters (truncated beyond); `body` may be omitted;
- no buttons/callbacks or other interaction — it's just a "reminder";
- the first call registers a Driftlet shortcut in the Start Menu (a system requirement for non-packaged apps to send notifications) — this is normal;
- keep the frequency low — users who get spammed will simply turn off notifications for the whole app.

#### Silent Printing (Permission `print`, Low Risk)

Prints the **calling skin's own window** without any dialog. What lands on paper is
still decided by the page — `@media print` selects the printable content and `@page`
the size, i.e. exactly the same rendering path as `window.print()`. This command only
replaces the "open dialog, click Print" step, so a skin never needs a second layout.

```js
// 100×30 mm label stock, no margins, system default printer
const status = await window.driftlet.invoke('skin_print', {
  page_w_mm: 100, page_h_mm: 30, margins_mm: 0, copies: 1,
});
// 'succeeded' | 'printer_unavailable'
```

With `driftlet.js` that same call is `await Driftlet.print({ page_w_mm: 100, page_h_mm: 30 })` — keys spelled verbatim (the wrapper passes them straight through; camelCase works too, since Tauri accepts both spellings).

- Argument keys are exactly those in the table below (they are the command's contract —
  they don't change between releases):

  | argument | unit / range | default | meaning |
  |---|---|---|---|
  | `page_w_mm` / `page_h_mm` | mm, both must be 10–1000 | unset | paper size; missing or out of range **does not override** the size, the driver default applies |
  | `margins_mm` | mm, 0–25.4 | `0` | same margin on all four sides |
  | `scale` | 0.1–2.0 | `1.0` | page scale |
  | `copies` | 1–999 | `1` | copies (one call can print many pages) |
  | `printer` | string | empty | printer name; empty = system default. A name matching no installed printer reports `printer_unavailable` rather than quietly picking another device |
  | `background` | boolean | `false` | whether CSS backgrounds print |

- Headers and footers are always off, and backgrounds are off unless you ask: label and
  receipt skins should **not** enable `background`. Anything that must appear on paper
  has to be drawn with borders or SVG — elements painted through CSS backgrounds vanish
  under the default settings.
- There is a receipt: `succeeded` / `printer_unavailable`. An outdated runtime, a COM
  failure, or no result within 30 seconds (offline, out of paper, hung driver) rejects
  with a readable message. With no dialog in the way, the skin must be able to see for
  itself whether paper actually came out.
- Rate limited to **1 call per second per skin**; the limit only stops accidental
  double-clicks, not multi-page jobs.
- Needs WebView2 runtime ≥ 1.0.1518.46 (already covered by the host's Chromium 111
  floor). On older runtimes the call rejects — fall back to `window.print()` by testing
  `hostVersion` or simply catching the error.

#### Power & Recycle Bin (Permission `system`)

```js
await window.__DESK_PP__.invoke('lock_workstation');                    // lock the session (same as Win+L)
await window.__DESK_PP__.invoke('monitor_off');                         // turn the display off (any input wakes it — not sleep)
await window.__DESK_PP__.invoke('sleep');                               // put the system to sleep (no force, no hibernate)
await window.__DESK_PP__.invoke('power_control', { action: 'shutdown' }); // shut down; also restart / logoff
await window.__DESK_PP__.invoke('empty_recycle_bin');                   // empty the Recycle Bin
```

- All of them take **no path/target parameters** — the `system` permission deliberately has no "launch an exe" channel (same line of defense as `open_external` accepting only the URI whitelist); to run programs use `run_command` under the `shell` permission;
- `power_control` does not force anything: apps with unsaved data may block the shutdown/restart and the user sees the system-level "apps are preventing shutdown" screen — a skin cannot bypass it to silently discard data;
- `empty_recycle_bin` performs the same regular emptying as Explorer (system confirmation box + progress + sound) — the final say over the destructive action stays with the user; a skin cannot empty silently. When the bin is already empty it succeeds immediately without the box;
- `sleep` rejects with a readable error on machines where sleep is disabled by system policy;
- `monitor_off` only turns the screen off (mouse/keyboard input wakes it) — it is neither locking nor sleeping; combine it with `lock_workstation` for "lock when away".

#### Microphone Spectrum (Permission `mic`)

Same pipeline and same return structure as `get_audio_spectrum` (system loopback, `media` permission), but captures **microphone input**:

```js
const { bands, peak } = await window.__DESK_PP__.invoke('get_mic_spectrum', { bands: 32 });
```

Rejects when there is no microphone device (or desktop-app microphone access is disabled in the system's privacy settings); lazy start, auto-release after 30 idle seconds — same as loopback.

#### Arbitrary-Path File Access (Permission `file_system`, High Risk)

```js
const text = await window.__DESK_PP__.invoke('skin_read_any_file', { path: 'D:\\notes\\todo.txt' });
await window.__DESK_PP__.invoke('skin_write_any_file', { path: 'D:\\notes\\todo.txt', data: 'hello' });
// with binary: true, payloads are base64 (read ≤32MB / write ≤16MB)

// List / create / delete
const entries = await window.__DESK_PP__.invoke('skin_list_any_dir', { path: 'D:\\notes' });
// → [{ name, is_dir, size }], directories first (same shape as the sandboxed skin_list_dir)
await window.__DESK_PP__.invoke('skin_create_any_dir', { path: 'D:\\notes\\archive' });  // multi-level, existing dir counts as success
await window.__DESK_PP__.invoke('skin_delete_any_path', { path: 'D:\\notes\\todo.txt' });
// directories: empty-only by default; a whole tree needs explicit recursive: true
await window.__DESK_PP__.invoke('skin_delete_any_path', { path: 'D:\\notes\\archive', recursive: true });
```

- **Absolute paths only** — relative paths are rejected (there is no working directory to resolve them against); **UNC network paths are always rejected** (`\\host\share` access triggers SMB connections and NTLM credential outbound); mutation targets containing `..` components are rejected as well;
- **The app's own data directories are off-limits for mutation (four forbidden roots)**: write/create/delete targets are judged via `ensure_mutable_any_path` and always refused when they land inside Driftlet's own data directories — `skins/`, `config/`, `update/` (the update directory), and the exe's program directory (covering Driftlet.exe itself / WebView2Loader.dll / the uninstaller; in the portable layout it is the parent of the other three roots, redundant but explicit, while in the non-portable fallback layout the four roots are disjoint and each applies independently). Otherwise a skin could rewrite its own `skin.json` to add `permissions` entries and silently break the install wizard's promise (permissions are re-scanned live on every call, so the change would take effect immediately), or swap the update installer to turn "Install now" into code execution. Reading and listing are not affected (whole-disk read is the declared semantics of this permission);
- Unlike the permission-free `skin_read_file` sandbox: these five have **no directory boundary** — the whole disk is reachable, so use them only when genuinely needed;
- Failures reject with the raw system error (file not found, access denied, …) without wrapping — a skin may surface it to the user as-is;
- Missing parent directories are created automatically on write (to create an empty directory use `skin_create_any_dir`);
- The text channel is likewise **UTF-8 (no BOM)** with strict decoding — for the mojibake pitfalls and BOM trick when exchanging text files with external tools, see the encoding note in "File Read/Write" above;
- Deletion is irreversible: a directory tree requires explicit `recursive: true` (so one command can't wipe a subtree by accident);
- **Display references go through the `__fs__` endpoint**: a skin declaring `file_system` can reference external files by URL without touching JS memory (base64 is for data processing; images/video belong here)——

```html
<img src="http://skin.localhost/__fs__?path=D%3A%5Cphotos%5Ccat.png">
```
(`path` is a percent-encoded absolute path; driftlet.js's `fileUrl(path)` builds it for you. Skins without `file_system` always get 404 from this endpoint; UNC paths (`\\host\share`) are always rejected — probing them would send NTLM auth outward. **Capacity rule**: non-Range requests (`<img>`/`fetch` and other whole-file references) are capped at **32 MB** (same as `skin_read_any_file`) and larger files get a 413; **for large files (video/audio) reference them with `<video>`/`<audio>` media elements** — the endpoint honors single-part `Range` requests (206, each response still capped at 32 MB), and the media stack continues with the next chunk, so multi-GB files play fine. **Web skins, note**: when a skin whose `entry` is an http(s) URL declares `file_system`, the remote site cannot call any command (remote origins are rejected by the framework), so `__fs__` is its only reachable capability and it lands on the site's current content — an `http://` entry's page can additionally be rewritten by a network middleman; use this only on https sites you fully control.)

#### Skin Window Config (Permission `control`, Medium Risk)

Read/modify **any** skin's (including your own) window configuration — the same set the manager's "Window" tab edits:

```js
// Enumeration entry: get all installed skins first (id/name_zh/name_en/version/author/loaded/hidden)
const list = await window.__DESK_PP__.invoke('skin_list_skins');

const cfg = await window.__DESK_PP__.invoke('skin_get_window_config', { skinId: 'pomodoro' });
// → { loaded, opacity, always_on_top, on_desktop, click_through, position_locked,
//     resizable, zoom, edge_snap, snap_gap, x, y, width, height }
// Omitting skinId (or passing empty) reads yourself: permission-free
await window.__DESK_PP__.invoke('skin_get_window_config', {});

await window.__DESK_PP__.invoke('skin_set_window_config', {
  skinId: 'pomodoro',
  patch: { opacity: 0.9, x: 100, y: 80 },   // include only the keys you change
});
// Omitting skinId writes yourself: **all keys are permission-free** (your own
// window is yours to adjust)
await window.__DESK_PP__.invoke('skin_set_window_config', { patch: { opacity: 0.6 } });
```

- **Omitted skinId = yourself**: the bridge never reveals a skin its own id, so self-operations don't need a hardcoded id (same convention as the two visibility commands) — acting on yourself is **fully permission-free** (same rule as self visibility);
- `patch` updates per key; an unknown key or a value of the wrong type rejects the **whole patch** — never half-applied (a rejection also leaves a warning in the host log — bridge calls usually carry a `.catch()`, so an error returned and swallowed looks like "the code ran but nothing happened");
- Supported keys: `opacity` (0.1–1.0) / `placement` (`"top"` | `"desktop"`, the two-state level — **the `always_on_top` / `on_desktop` booleans are accepted as aliases**, matching skin.json and what `skin_get_window_config` returns; the host only has these two layers, so `always_on_top: false` lands on the desktop layer rather than "back to a normal window", and writings that contradict each other reject the whole patch) / `click_through` / `position_locked` / `resizable` / `zoom` (0.5–2.0) / `edge_snap` / `snap_gap` / `x`, `y` / `width`, `height` (position and size are logical pixels; width/height are the visible, zoom-applied size);
- `x`/`y` and `width`/`height` may be given one-sided — the missing side takes the current configured value; when `zoom` and `width`/`height` are in the same patch, `zoom` is always applied first;
- `opacity` / `x,y` / `width,height` / `position_locked` / `resizable` require the target skin to be **loaded** (the runtime operations need a window) and reject "skin not loaded" otherwise; the other keys persist when unloaded and take effect on the next window creation;
- Changes land through the same implementations as the manager's commands (persist + live-apply), fully equivalent to acting in the manager panel; a skin's custom `settings` values are out of scope (that's §5.4 settings read/write — a skin can only change keys it declared itself);
- **The target skin receives a `desk-window-config-changed` event** (detail = `{ key, value }`; manager-panel changes dispatch it too — both paths share the same landing point). Position/size changes from dragging / border-resizing are not dispatched (the skin dragged it itself — it knows).

The same permission also covers the **three lifecycle commands** (`skin_load` / `skin_unload` / `skin_reload`) and the **two visibility commands** (`skin_hide` / `skin_show`) — all accept an omitted skinId meaning yourself (permission-free; see §5.4 for visibility):

```js
await window.__DESK_PP__.invoke('skin_load', { skinId: 'pomodoro' });
await window.__DESK_PP__.invoke('skin_unload', { skinId: 'pomodoro' });
await window.__DESK_PP__.invoke('skin_reload', { skinId: 'pomodoro' });
```

- When the target is **yourself** (a skin unloading/reloading itself): permission-free, and the command is fire-and-forget — the calling window is destroyed right after, so the return value is unreliable (same mechanism as the right-click menu's Reload/Unload);
- Load/unload/reload all emit the usual `skin-loaded` / `skin-unloaded` events, so the manager's list and config page stay in sync.

#### `http_request` — Arbitrary HTTP Requests (Permission `network`, Low Risk)

Goes beyond the page `fetch`'s CORS limits — any http(s) URL, custom headers, text/binary payloads. `network` is a low-risk permission: what it gates is the **capability delta** (reading arbitrary public URL responses beyond CORS, with any method/headers — the part page `fetch` cannot reach); sending data out cannot be gated anyway (`no-cors` POST), and the page's restricted `fetch` channel stays ungated:

```js
const res = await window.__DESK_PP__.invoke('http_request', {
  url: 'https://api.example.com/data',
  method: 'GET',                 // default GET; GET/POST/PUT/PATCH/DELETE/HEAD
  headers: { 'Accept': 'application/json' },
  // body: '...',                // optional payload; with binary: true it is base64-decoded before sending
  // timeoutMs: 15000,           // default 15s, clamped 1–60s
  // binary: true,               // binary channel: request body sent as base64, response body returned as base64
});
// → { status, body, headers, truncated }; body truncated at 4MB (truncated=true)
```

- **HTTP error statuses do not reject**: 4xx/5xx return `status` and `body` as usual (error-page bodies are often useful); only transport failures (DNS, connection, timeout) reject;
- **Local/internal addresses are always rejected (SSRF guard)**: `localhost` hostnames and loopback/link-local/private/unspecified/broadcast IPs (127.x, `::1`, 10.x, 172.16–31, 192.168.x, 169.254.x, 0.0.0.0, …) cannot be requested, and numeric IP literals (`2130706433` / `0x7f000001` / `127.1`, … — inet_aton forms) are caught by the same rules after being resolved back to their IPv4 address — low risk does not mean the internal network is readable; **redirects are re-checked per hop** (scheme and private-address test on every hop, max 3 hops) — so a 302 cannot be a corridor past the guard;
- `binary: true` is for binary content like images/fonts — the text channel lossy-replaces invalid UTF-8 (binary data would be corrupted);
- response headers come back in `headers` (only the first value of a repeated header is kept) — `Content-Type` etc.

### 5.4 Permission-Free Commands (Settings Read/Write / Logging / Visibility / Broadcast)

#### `skin_get_setting` — Read Your Own Setting Value by Key

```js
const value = await window.__DESK_PP__.invoke('skin_get_setting', { key: 'api_key' });
```

- Only keys **declared in your own skin.json `settings`** can be read; undeclared keys are rejected;
- returns the effective value of the key (the user's saved value, or the schema default if unsaved);
- any type can be read — it is **the only channel for reading `password`-type values** (§4.3); for normal types `__DESK_PP__.settings` is more convenient, no need for this command;
- identity comes from the window itself; a skin cannot read other skins' settings.

#### `skin_set_setting` — Write Your Own Setting Value

Writes the value of a custom setting item into `settings.json` in its own folder, sharing the same data with the manager's "Skin Settings" tab. Usage and contract: see §4.4.

#### Console Output — Forwarded to the Host Log Automatically (Zero Integration)

F12 DevTools is disabled by the platform in skin windows (enable Settings → Advanced → Developer Mode for on-device debugging, then F12 / Ctrl+Shift+I opens it), so the injected bridge automatically forwards the page's console output to the host log — no code needed:

- `console.log/info/debug` are recorded as info, `console.warn` as warning, `console.error` as error; format directives in the first argument (`%s/%d/%i/%f/%o/%O/%%/%c`) are substituted per the Console spec — `%d/%i` truncate, `%c` consumes its style argument and prints nothing, unfilled directives stay literal and leftover arguments are still appended — so `console.log('offset=%s', 0.5)` forwards as `offset=0.5`;
- uncaught script exceptions (with file and line), unhandled Promise rejections, resource load failures (img/script/link), and CSP violations also land in the log as errors;
- view them in **Manager → Settings → Advanced → Logs → Open Log Window** — the source filter narrows down to a single skin;
- forwarding has built-in flood protection (consecutive duplicates collapse into `(xN)`, batched reporting every 250 ms, overflow dropped with a notice) — still, avoid logging from hot paths (e.g. a `requestAnimationFrame` callback);
- automatic forwarding needs no permission declaration and no integration — existing skins benefit as-is.

#### `skin_log` — Send a Message to the Host Log Window Explicitly

```js
await window.__DESK_PP__.invoke('skin_log', { level: 'warn', message: 'API response empty, using cached data' });
```

- The explicit channel beyond automatic console forwarding: for business events that aren't errors but are worth recording ("fell back to cached data");
- `level` only accepts `'warn'` / `'error'`; anything else (or omitted) is recorded as info (operation event);
- the message goes into the host's in-memory ring buffer (cap 1000 entries, each message truncated to 1000 chars), visible in the log window; the source label automatically carries your skin id (`skin:<id>`) — no need to add one, and it cannot be forged;
- while the log window is closed, messages stay in the backend only — zero frontend overhead;
- no permission declaration needed (messages never leave the local log buffer); the backend only identifies the caller via its window identity.

#### `skin_hide` / `skin_show` — Hiding and Showing Skin Windows

```js
await window.__DESK_PP__.invoke('skin_hide', {});                     // hide yourself (free)
await window.__DESK_PP__.invoke('skin_show', {});                     // show yourself (free)
await window.__DESK_PP__.invoke('skin_hide', { skinId: 'pomodoro' });  // hide another skin (needs control)
await window.__DESK_PP__.invoke('skin_show', { skinId: 'pomodoro' });  // show another skin (needs control)
```

- Omitting `skinId` (or passing your own id) acts on yourself: **permission-free** (only your own visibility — the "dismiss after reading" / "reappear on schedule" patterns);
- Targeting another skin requires the **`control` medium-risk permission** (changing others' visibility, same tier as window config / lifecycle);
- `skin_show` only shows — it does **not** steal focus (reappearing must not interrupt the user); an unloaded target rejects "skin not loaded";
- the tray checkbox and the manager's "Hidden" badge keep working through the same `sync_tray_toggle_item` funnel; the user-side recall paths (global hotkey / tray checkbox) always remain available.

#### `skin_broadcast` — Inter-Skin Event Broadcast

Broadcast a custom event to **all loaded skins** (including yourself) for cross-skin data flows:

```js
// Send
await window.__DESK_PP__.invoke('skin_broadcast', { channel: 'media-state', payload: { playing: true } });

// Receive
document.addEventListener('desk-skin-message', (e) => {
  const { channel, from, payload } = e.detail;   // from = sender skin id
  if (channel === 'media-state') { /* … */ }
});
```

- `channel` is 1–64 bytes (UTF-8 byte count — non-ASCII names cap out lower, e.g. 3 bytes per CJK character); `payload` is any JSON value (≤16KB serialized);
- you also receive your own broadcasts (filter by `from` when needed);
- it only delivers DOM events and touches no host state, hence permission-free; a skin being unloaded won't receive (its window is gone from the registry).
- **Permission-free means unauthenticated: channel names are public to every loaded skin, and any skin can post to any channel** — don't treat broadcast content as trusted input (don't act on a channel name alone); validate `from` and `payload` like any other event source on the page.

### 5.5 Call Boundary (Commands Skins Can't Reach)

`__DESK_PP__.invoke` is technically a straight pass-through, but **the backend gates every command by the calling window's identity**:

- Manager-only commands (install/uninstall/load skins, modify window config, modify global settings, autostart, preview capture, etc.) **can only be called from the manager window** — skin calls are rejected: `This command can only be called from the manager window`. Don't try to call them, and don't try to forge an identity (identity comes from the window itself and cannot be forged).
- Bridge-internal commands `start_skin_drag` / `start_skin_resize` / `show_skin_context_menu` are used by the injected script on drag/resize press and right-click; skins must not call them directly.
- The complete list of commands actually available to skins = everything listed in §5.2–§5.4 of this document. This chapter will be updated in sync when future versions add capabilities.

### 5.6 Error-Handling Conventions

- When a command fails, the rejection value is a **human-readable message** (almost always in the manager's UI language; a few parameter-validation messages — e.g. from `skin_broadcast` / `skin_set_menu_items` / `http_request` — are hardcoded English) — fine for displaying in place or logging, but never branch your program logic on the message text.
- "No data" is expressed through return values, not errors: queries return `null` or a flag (`get_media_info` resolves `null` with no playback session, `get_battery_info` uses `has_battery`, `get_foreground_window_info` is `null` in rare cases); only actions reject on failure (`media_control` with no session, `set_volume` failures, and so on).
- To branch on host capabilities, read `__DESK_PP__.hostVersion` and compare numeric version segments — don't call-then-catch to probe whether a feature exists.

---

## 6. Security Model

Driftlet's design premise: **a skin is third-party, network-capable local code**. The platform draws a clear line between you (the author) and the user — this section explains what the platform enforces, what it doesn't, and where your responsibility lies.

### 6.1 Platform-Enforced Boundaries

| Boundary | Description |
|------|------|
| Manager command isolation | Any manager command called from a skin window is rejected by the backend (§5.5); a skin cannot install/uninstall/tamper with other skins or the global config |
| Permission declarations | Sensitive capabilities (§5.2–§5.3) must be declared in skin.json and are **shown to the user one by one at install time** (flagged in three risk tiers: `shell`/`system`/`file_system` high risk, `registry`/`clipboard`/`mic`/`control` medium risk, `media`/`notify`/`print`/`sys_info`/`network`/`open_link` low risk); undeclared means rejected |
| File sandbox | File read/write is confined to the skin's own folder (`..`, absolute paths, colon path segments, and symlink escapes rejected; 32MB/16MB read/write caps); `skin.json` and the user's `settings.json` are read-only to every skin — the sandbox itself is the boundary, so file read/write needs no permission declaration |
| Settings isolation | `settings.json` is never served over `skin://` (including 8.3 short names, NTFS streams, and other variants); a skin's setting values are unreachable by other skins |
| Password protection | `password`-type setting values are never injected at serve time (always empty strings in the baked `__DESK_PP__.settings`); only the owning skin window can read them via `skin_get_setting`; a manager-side save is synced into that same window (same domain, no privilege crossed) |
| Package install hardening | `.dskin` extraction guards against path traversal (zip-slip), caps the total by actual extracted bytes (anti zip-bomb), limits file count, and rolls back on staging failure |

### 6.2 What Skins Can Do (Unrestricted)

- Full browser capabilities: DOM, Canvas, WebAudio, `fetch`/`WebSocket` to any external network (cross-origin subject to the target server's CORS; tag-based loading unrestricted);
- **Same origin** with other skins (`http://skin.localhost`): can request other skins' ordinary resource files (e.g. images) — this is inherent to the protocol design; private data is protected by the "settings isolation + password protection" pair (§6.1), so always use `password` setting items for private data, never plain files in the skin folder;
- with declared permissions, the corresponding local capabilities (§5.3).

### 6.3 The Author's Security Responsibilities

The platform can't see inside skin pages; the following are on you:

- **Prevent XSS**: assign dynamic content (user input, task text, network responses) via `textContent`, or escape it before putting it into `innerHTML` — skin setting values and task lists are all user-editable; splicing them straight into HTML is an injection. The example skin `controls-demo` renders everything via `textContent` and demonstrates this correctly.
- **Only load scripts and resources you trust**: skin pages have no CSP protection — one hijacked CDN script gets your full page capabilities (including the command channel of declared permissions). Bundle resources locally where possible.
- **Minimize permissions**: declare only what you actually use — the install page shows users the declaration list; over-declaring directly hurts install willingness and user safety.
- **Declare purposes honestly**: explain what each permission is for on the release page; `shell`, `system`, and `file_system` are flagged high risk, `registry`, `clipboard`, `mic`, and `control` medium risk, and `media`, `notify`, `print`, `sys_info`, `network`, and `open_link` low risk.

---

## 7. Development Workflow and Debugging

### 7.1 Three Ways to Install

1. **During development (recommended)**: copy the skin folder directly into `<install dir>\skins\`, click "Refresh" in the manager and it appears; click "Load" to run it. After editing code, right-click the skin → "Reload Skin" for instant effect.
2. **Install via the manager**: click "+ Add Skin" and pick a `.dskin` file; the install wizard pops up (showing skin info and permission declarations); confirm to install.
3. **Double-click install**: the installed app registers the `.dskin` file association; double-clicking a skin package launches Driftlet and enters the same install wizard.

During development you can also test the full double-click install chain with a command-line argument: `npm run tauri dev -- -- "D:\path\x.dskin"`.

Additionally, Settings → Advanced → Developer mode (off by default) bundles two development aids: in debug builds (`npm run tauri dev`), a watcher recursively watches the whole skins directory and a loaded skin reloads automatically after its file changes settle behind a 300 ms debounce — no manual right-click reload needed; in any build, pressing F12 or Ctrl+Shift+I inside a skin window opens DevTools.

### 7.2 Debugging in a Plain Browser

A skin is essentially a web page — layout, styles, and most logic can be debugged by opening `index.html` directly in a browser (or via the frontend preview after `npm run dev`):

- Without the bridge, `window.__DESK_PP__` is `undefined` — use optional chaining `?.` with defaults for all access (§5), and the page renders fine in a bridge-less environment;
- to mock setting values, assign `window.__DESK_PP__ = { settings: { ... } }` manually in the browser console;
- parts depending on backend commands (system info, file read/write) can only be tested for real inside the manager.
- with the `demos/driftlet.js` wrapper, a missing bridge makes every command reject a clear `Error` — catch it and the page renders fine offline.

### 7.3 Troubleshooting

| Symptom | Check first |
|------|------|
| Skin is blank after loading | Whether the entry file name matches `entry`; whether asset references were written as `skin://` directly (use relative paths instead, §3.1) |
| Styles/scripts silently not loading | Same as above — `skin://` subresources can't resolve on Windows; check whether they were written in the absolute `skin://` form |
| Settings changes have no effect | Whether you listen to `desk-setting-changed`; whether `key` matches the declaration |
| password reads as an empty string | This is by design — use `skin_get_setting` instead (§4.3) |
| Command errors "has not declared the '...' permission" | Add the permission to `permissions` in `skin.json`, then **reload the skin** (permissions are read live on every call; no reinstall needed) |
| Command errors "can only be called from the manager window" | You called a manager-only command — see §5.5; switch to the skin commands listed in this document |
| Window position/size not as expected | Trust the "Position & Size" section of the config panel (logical pixels); check whether any element has a fixed size exceeding the window |
| File read/write errors "Invalid path" | Paths must be relative to the skin folder; no `..`, drive letters, or colons |
| Want to see a skin's output while it runs in the manager | Open Manager → Settings → Advanced → Logs and filter by your skin — console output and errors land in the log automatically (§5.4); use `skin_log` for explicit business events |

---

## 8. Packaging and Distribution (.dskin)

A skin is ultimately distributed to users as a single `.dskin` file — it is simply a zip archive.

### 8.1 Generating a .dskin (two routes, one set of checks)

- **From the manager**: the **Package .dskin** button on the skin card → a dialog confirms the skin info and lets you edit name / author / version / description (**written into the exported package only — the installed skin is never modified**) → then choose where to save.
- **From the command line** (no Node.js or Rust needed; the installed Driftlet binary ships the subcommand):

```
driftlet.exe pack <skin folder> [output directory]
:: e.g. driftlet.exe pack .\my-skin  →  produces my-skin-1.0.0.dskin in the current directory
::      driftlet.exe pack .\my-skin D:\out --name My Skin --author Me --version 1.2.0
```

Pre-pack validation uses **exactly the same rules** as the install side (strongly-typed skin.json parsing, valid `id`, entry file existence, legal setting item types); failures report the exact line and column — if it packs, it installs:

- Structural errors (e.g. `window.width` written as a string, a nonexistent setting item `type`) are rejected outright with line/column positions;
- a missing `version` prints a warning (not blocking, but update detection degrades — recommended to add it);
- a non-numeric-dotted `min_host_version` (e.g. `"1.2-beta"`) only prints a notice and does not block (same rule as the install side; a numeric-segment version like `"1.0.5"` is recommended);
- auto-excluded: `settings.json*` (user data), `.git` / `.svn` / `node_modules` directories, existing `*.dskin` artifacts, `.DS_Store` / `Thumbs.db` / `desktop.ini`;
- over-limit is rejected outright: 256 MB archive / 1 GB extracted / 10000 files.

Both routes call the same implementation (the host's `crate::skin::package::create_package`), so there is no room for a packer-accepts / installer-rejects split.

### 8.2 Manual Packaging

1. Make sure `skin.json` declares `id` and `version`.
2. Zip the skin files: `skin.json` must sit at the archive **root** (or under exactly one same-named folder); don't mix multiple skins into one package; don't include `settings.json`.
3. Rename the extension from `.zip` to `.dskin` (a plain rename; contents unchanged).

### 8.3 Install/Update Behavior on the User Side

- Both entry points (the manager's "+ Add Skin", double-clicking a `.dskin`) share the same install wizard: it first validates whether it's a legal skin package (can `skin.json` be found and parsed, does `id` exist, does the entry file exist), clearly stating the reason if invalid; the confirmation page shows the skin's name, version, author, description, and **all permission declarations** (flagged in three risk tiers: high-risk red / medium-risk yellow / low-risk blue).
- When the same `id` is already installed, version numbers decide: higher version → "Update", same version → "Reinstall" (overwrite), lower version → "Downgrade" — all labeled on the confirmation page.
- **Update/reinstall/downgrade all keep the user's settings data**: window config is stored per `id` in the global config.json, decoupled from skin files; user values from the "Skin Settings" tab live in `settings.json` in the skin folder — taken out before install and written back after replacement (user values win over a same-named file in the package). New setting items use defaults; data of removed setting items lapses automatically.
- `settings.json` (including `.bak` / `.tmp`) is **user data and should never enter a distribution package** — the packer excludes it automatically; don't include it in manual packaging either (even if it slips in, it gets overwritten by the user's existing values at install time).
- A running skin is unloaded first and **stays unloaded** after update/reinstall/downgrade — the user reloads it in the manager when needed (the install wizard's "Load Now" works too).

### 8.4 The Preview Image (preview.png)

The preview image is the user's first impression of your skin in the manager's library list. Two sources — pick either (**a file in the folder always wins**):

- **Hand-designed image**: place `preview.png` (or `preview.jpg` / `preview.jpeg` — the first of these names found wins) in the skin folder root. It ships with the `.dskin` to your users (it is not on the packaging skip list).
- **Captured in the manager**: the "Capture Preview" button in the config panel's "Actions" section captures the skin window's current WebView2 render output (transparent backgrounds preserved correctly), overwriting `preview.png` — back up your hand-made image first if you care about it.

**Dimension facts** (why you don't need to fuss over capture pixels):

- A capture = **the skin window's current physical pixel size** (logical window width/height × the current display's DPI scale), not a fixed value. For a good capture: size and stage the window the way you want it shown, then capture. Before writing, the manager automatically downscales the longest side to **640 px** (the list display area is only 226×96 — a full-size bitmap just wastes memory) — no need to shrink a large capture by hand, but **still compose for the display area's aspect ratio**.
- The manager's list displays it in a fixed area of about **226 × 96 CSS px** (aspect ratio ≈ 2.35:1), scaled with `contain` — any excess margin reveals the dotted canvas underneath. **Images of any size display correctly**; the closer to 2.35:1, the less letterboxing.

**Recommended specs for a hand-designed image**:

| Item | Recommendation |
| --- | --- |
| Aspect ratio | Around 2.35:1 (almost no letterboxing under `contain`) |
| Resolution | **904 × 384** (4× the display area — crisp on high-DPI screens; 452 × 192 is the floor) |
| Format | PNG (transparency allowed) or JPG (smaller when you don't need transparency) |
| File size | ≤ 200 KB (smooth decoding while the list scrolls; oversized files stutter) |
| Dimension cap | Longest side ≤ **1280 px** — a hard check at both install and packaging, rejected beyond it (decoded pixels ≈ width×height×4 bytes stay resident in the manager process; a 96px-tall card never needs a giant original) |
| Content | The skin's most representative state (the preview is shown pure in the manager — no text overlaid on it) |

Design note: at 226 px wide in the manager, full-desktop-screenshot detail turns to mush. **A zoomed-in fragment, a simplified composition, one clear subject** reads as your skin far better than a pixel-faithful 4K capture.

### 8.5 Driving the Running Instance from the Command Line

During skin development, repeating "package → click Load → click Unload" wears you down. The installed Driftlet ships a control plane that scripts and agents can drive directly:

```
driftlet.exe --help                 :: every command and argument
driftlet.exe list                   :: skin list (id / whether loaded)
driftlet.exe list my-skin           :: each setting's current value, its source (override/default), type and range
driftlet.exe layouts                    :: layout presets (id / skin count / name)
driftlet.exe window my-skin             :: window config (position / size / zoom / opacity / placement / lock / click-through)
driftlet.exe set-window my-skin x=200 opacity=0.8 always_on_top=true
driftlet.exe send-event my-skin refresh {"n":3}  # send a custom event into the skin page (it arrives as x-cli-refresh)
driftlet.exe logs                       :: host warnings plus skin console errors, one per line
driftlet.exe logs 50 cli warn           :: only command-line sourced warn rows (a number is the watermark; level words and source substrings go anywhere)
driftlet.exe set-setting my-skin theme sora
driftlet.exe apply-layout work          :: apply a layout preset by name or id
driftlet.exe load my-skin
driftlet.exe unload my-skin
driftlet.exe install D:\out\my-skin-1.0.0.dskin
driftlet.exe remove my-skin --defer      # folder locked: detach now, the startup sweep deletes it later
```

Five things to know:

- **Write operations need the switch first**: Settings → Advanced → "Allow command-line control of this Driftlet" (off by default). `status` / `list` need nothing (`logs` is a read as well, but log lines carry paths and URLs, so it follows the switch).
- **`--json` gives machine-readable results** (`ok` / `data` / `error.code`). Error codes are stable, so branch on the code rather than parsing human text.
- **Window properties go through `window` / `set-window`, not through a `skin.json` setting**: always-on-top, opacity, position and size are host capabilities, and `set-window` takes exactly the same keys as the bridge's `skin_set_window_config` patch (same validation, same landing point). `set-setting` only accepts keys declared in `skin.json`, and when it hits a host window property name it points you at `set-window`.
- **To let the command line poke your skin, listen for `x-cli-<name>`**: `driftlet.exe send-event my-skin refresh '{"n":3}'` is equivalent to running `document.dispatchEvent(new CustomEvent('x-cli-refresh', {detail: {n:3}}))` in the page — `detail` is exactly the JSON text you passed (**in your key order** — the host does not reshuffle it); anything that is not valid JSON arrives as `detail.text`. The host dispatches **that one event and nothing else**: it does not run code for you and does not hand the caller the permissions this skin declared. What the skin does with the event is yours to decide, and a `skin_log` reply is readable through `driftlet.exe logs`. Event names are limited to letters, digits, `-_.` and 64 characters; the `x-cli-` prefix keeps them out of the host's `desk-*` namespace.
- **After editing `skin.json` in the skin folder you still reinstall**: `install` takes the content from the `.dskin` package. Editing files inside the installed directory directly means bypassing the install path — fine while debugging, but before releasing run `driftlet.exe pack` once to verify.

The full permission model and undo semantics are in the "The CLI Control Plane (Named Pipe)" section of the critical-mechanisms doc.

---

## 9. Release Checklist

Go through these one by one before packaging:

- [ ] `skin.json` declares a valid `id` (lowercase letters/digits/dashes, not a reserved device name) and `version`
- [ ] `skin.json` fields are complete (at least one of `name_zh` / `name_en`; author / version / description); file < 1 MB
- [ ] All assets are inside the skin folder, referenced with **relative paths**; no external CDN dependencies (or graceful offline degradation confirmed acceptable)
- [ ] No opaque background covering the desktop under transparency
- [ ] Drag areas use `.drag-region`; no `-webkit-app-region: drag`
- [ ] Verified in the manager by shrinking the window to half and doubling it: content adapts fully — no clipping, no window-level scrollbars (§3.3)
- [ ] If `settings` is declared: `key`s all unique, types correct (one of the 24), `default`s match their types
- [ ] Group text: either skip `group_en` entirely or set it for **every** control in the group (avoids two split cards in the English UI, §4.5); every field that needs bilingual has its `*_en` (§4.5)
- [ ] Setting reads have fallbacks (`?.` + `??`), and `desk-setting-changed` is listened to for live application
- [ ] `password`-type values are read via `skin_get_setting`, not relying on values in `__DESK_PP__.settings` (always empty strings at serve time; a manager-side save syncs them into this window at runtime — never trust the baked copy)
- [ ] Dynamic content is rendered via `textContent` or escaped; no user-editable values spliced raw into `innerHTML` (§6.3)
- [ ] If sensitive APIs are used: `permissions` declares only what's actually used (§2.3), and the declaration list shown in the install wizard is one you can stand behind
- [ ] Bridge-less scenarios (opened in a plain browser) don't throw (`?.` defense, §7.2)
- [ ] If you rely on commands/controls introduced in a newer version: declared `min_host_version` (install-time warning), or degrade at runtime via `__DESK_PP__.hostVersion`
- [ ] A `preview.png` is provided, or a preview was captured in the manager (specs and recommended resolution in §8.4)
- [ ] Packaged into a `.dskin` (manager button or `driftlet.exe pack`), and actually installed/updated once in the manager to verify (including the permission declaration display)

---

## 10. Example Skins

The repo ships seven example skins. `controls-demo` is the reference implementation of the settings system and page conventions; `sys-monitor` / `media-hub` / `toolbox` together cover most backend commands callable by skins (§5.2–§5.4; `http_request` under `network` has no demo skin) and are the reference for API usage; `deepseek-balance` is the reference for networked query skins; `power-tools` demonstrates the `file_system` (high risk) and `control` (medium risk) permissions; `web-view` is the reference for iframe-embedded web skins (zero permissions). Strongly recommended to read their code before starting:

| Skin | What it demonstrates |
|------|----------|
| `demos/controls-demo` | All 24 setting control types + groups + descriptions + Chinese/English bilingual (§4.5), HTML/CSS/JS split with relative-path references, the manager's modern material (cool paper background + floating white cards + soft shadows; three light background tints: cool paper / warm white / mist blue), the fill + internal scroll paradigm, the schema read via `fetch('skin.json')` on a relative path with control labels/groups/options rendered per the bridge language, `desk-language-changed` driving the UI language to follow the manager instantly (§4.5), setting values live-applied in the demo area (accent color / progress bar / status dot / font / background tint / panel density / stepper-driven ticker interval), `password`-type values read via `skin_get_setting`, and rendering entirely with DOM APIs / `textContent` |
| `demos/sys-monitor` | The full §5.2 read-only system-info set: CPU (total bar + per-thread mini bars) / GPU / memory / disks (incl. per-volume space) / network (rates + local IPs) / OS / top-5 processes (sortable by CPU or memory) / battery / idle time / foreground window / monitors; rate readings poll every 1s (first call is a zero baseline), static info reads once at startup, polling pauses while the page is hidden. Permission `sys_info` (low risk) |
| `demos/media-hub` | Volume read/set/mute, SMTC media info (cover / progress / status / seekable; 1s polling, paused while the page is hidden with a catch-up poll when it becomes visible again) and playback control (play_pause/next/previous) + draggable progress-bar seeking (`media_seek`, locks read-only when the source doesn't support it), dual-source spectrum from system loopback and microphone (live canvas bars + peak line, paused while hidden, device auto-released ~30s after polling stops), toast notifications; permissions `media` + `mic` + `notify` |
| `demos/toolbox` | Clipboard read/write, skin-directory file write/read/list/delete, read-only registry (preset + custom keys), command execution (preset `ver`/`ipconfig` + custom, showing code/stdout/stderr), opening links (URI whitelist http(s)/mailto/ms-settings, including a rejected local-path demo), `skin_get_setting` / `skin_set_setting` (the only read channel for `password` values, writing settings back, syncing manager-side edits via `desk-setting-changed`); permissions `registry` / `shell` / `clipboard` / `system` |
| `demos/deepseek-balance` | Reference for networked skins: direct `fetch` of an external REST API (DeepSeek balance query — the server returns CORS allow headers, §3.4), the API key stored in a `password` setting and read via `skin_get_setting` (§4.3), the official whale logo (icon region cropped out of the wordmark SVG, inlined with `currentColor` so it tints with the theme), scheduled auto-queries (configurable interval) + pause while hidden / catch-up query on becoming visible + a manual refresh button, a configurable low-balance warning line (amber figure + badge), a Windows notification on dropping below the line (edge-triggered, re-arms after recovery), one-click top-up page via `open_external`, OK / low-balance / query-failed / unconfigured status badge, live-applied accent color and topped-up-balance toggle (granted balance shown only when present), Chinese/English bilingual; permissions `open_link` + `notify` (all low risk) |
| `demos/power-tools` | Demo of the two elevated permissions — `file_system` (high risk) + `control` (medium risk): arbitrary absolute-path file read/write (`skin_read_any_file` / `skin_write_any_file` — failures reject with the raw system error; binary via base64), and reading/patching any skin's window config (`skin_get_window_config` / `skin_set_window_config` — whole-patch validation, one-sided position/size merging, zoom before size); permissions `file_system` (high-risk red) + `control` (medium-risk yellow) |
| `demos/web-view` | Reference for iframe-embedded web skins (zero permissions): a local shell (drag-bar title strip + refresh button + status dot) embedding any site page in an iframe — the site URL is a setting (switching it in the manager swaps the page live), the bridge is fully functional (dragging / right-click menu / settings), cookies are shared with the WebView2 user-data folder (persist after one login), timed reload by reassigning the same src (cross-origin frames can't touch contentWindow) + an auto-refresh toggle (off = manual refresh only), pause while hidden / catch-up on visible, and a guidance empty state when unconfigured; requires the target site to allow framing (no `X-Frame-Options` / `frame-ancestors` restriction) |

The seven skins `controls-demo` / `sys-monitor` / `media-hub` / `toolbox` / `deepseek-balance` / `power-tools` / `web-view` also follow: bilingual UI that follows the manager language, dynamic content rendered exclusively via `textContent` / DOM APIs, no crashes when the bridge is missing (plain-browser preview), and rejected-command error text displayed inline in the corresponding card.

`controls-demo` and `web-view` declare no `permissions` — every capability they use is in the permission-free baseline; `sys-monitor` declares only the low-risk `sys_info`.
