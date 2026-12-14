# Helix Sessions

Herdr plugin that shows every running Helix session across all Herdr
workspaces in a sidebar pane, drawn like Herdr's own spaces and agents lists.
Jump to any editor with one key or a click.

## Requirements

- Herdr 0.9.3 or newer on Linux or macOS
- Rust 1.85 or newer (`cargo` on `PATH`) to build during install
- `file-name` and `file-modification-indicator` in Helix's statusline

## Install

Install from GitHub. Herdr builds the plugin with Cargo during install:

```sh
herdr plugin install kremeshnoi/herdr-helix-sessions
```

Or clone, build, and link locally while developing:

```sh
git clone https://github.com/kremeshnoi/herdr-helix-sessions.git
cd herdr-helix-sessions
cargo build --release
herdr plugin link .
```

`herdr plugin link` does not run build commands, so rebuild with
`cargo build --release` after local changes.

## Helix statusline

Helix has no remote API, so the plugin reads the statusline from the pane's
screen. It needs the file name and the modification indicator there, in any
section. Helix's default statusline already has both. With a custom one, add
them to `~/.config/helix/config.toml`:

```toml
[editor.statusline]
center = ["file-name", "file-modification-indicator"]
```

## Toggle with a keybind

Add this keybind to Herdr's `config.toml`, then run `herdr server reload-config`:

```toml
[[keys.command]]
key = "prefix+shift+x"
type = "plugin_action"
command = "kremeshnoi.helix-sessions.toggle"
description = "helix sessions"
```

Manual controls:

```sh
herdr plugin action invoke kremeshnoi.helix-sessions.toggle
herdr plugin pane open --plugin kremeshnoi.helix-sessions --entrypoint sidebar --placement split --direction right
```

The toggle action opens the sidebar as a 36 column split to the right of the
focused pane and closes it when it is already open in the current tab. Toggling
from another tab moves the sidebar there.

## Usage

| Key | Action |
| --- | --- |
| `j` / `↓` | Next session |
| `k` / `↑` | Previous session |
| `Enter` / `l` / click | Focus that Helix pane |
| `r` | Refresh now |
| `q` / `Esc` | Close the sidebar |

Each entry shows the workspace on the first row, plus the tab when the
workspace has more than one, and the current file on the second row. The
highlighted row follows the Helix pane you last focused and moves with
`j`/`k`; it uses the same `active_row_bg`, bold `text`, and `mauve` accents as
the active workspace in Herdr's sidebar.

Status indicators use Herdr's default `dots` style and your theme colors:

| Dot | Herdr state | Helix state |
| --- | --- | --- |
| `○` | idle | Current file saved |
| `●` | working | Current file has unsaved changes, shown as `[+]` |
| `·` | unknown | No file name found in the statusline |

The pane title uses the Nerd Font DNA glyph (`nf-md-dna`, U+F0684), since Nerd
Fonts has no Helix logo, so it needs a Nerd Font in your terminal.

## Configuration

Set the sidebar width in columns in the plugin config file. Print its directory
with `herdr plugin config-dir kremeshnoi.helix-sessions`:

```toml
width = 36
```

## How it works

- Subscribes to Herdr pane, tab, and workspace events and refreshes as soon as
  one arrives. A 1.5 second background poll also picks up Helix starting,
  quitting, switching files, and saving.
- Reads `session.snapshot` and `pane.process_info` over the Herdr socket to find
  panes whose foreground process is `hx` or `helix`.
- Reads each pane's visible screen with `pane.read`, takes the statusline from
  the bottom two rows, and picks the segment that names an existing file
  relative to Helix's working directory. `[+]` on that row marks unsaved
  changes.
- Reads `[theme]` from Herdr's `config.toml`
  (`HERDR_CONFIG_PATH` is honored) and uses the matching built-in palette from
  `palettes.json`, generated from Herdr's own themes, plus any `[theme.custom]`
  overrides.
- Jumps with a single `pane.focus` request, which also switches workspace and
  tab.

`target/release/herdr-helix-sessions list` prints the detected sessions as JSON
lines, which helps when debugging.

## Notes

- Only the buffer shown in the bottom statusline counts: Helix draws no
  statusline for hidden buffers, so their unsaved changes are not seen.
- A new file that is not on disk yet shows the `unknown` state until it is
  saved.
- Stores the open sidebar pane id under `HERDR_PLUGIN_STATE_DIR` and only ever
  closes panes owned by this plugin.
- Herdr plugins cannot draw into the native sidebar yet, so this is a regular
  split pane.

## License

MIT
