# GR3YB4RT

A terminal emulator written in Rust, with a hacker look and built for the modern Linux
desktop.

<p align="center">
  <img src="docs/screenshots/themes/violet-void.png" alt="GR3YB4RT with the Violet Void theme and a Powerlevel10k prompt" width="900">
</p>

## What is GR3YB4RT

- **Rust + GTK4 / libadwaita**: native GNOME interface.
- **`alacritty_terminal` VT core**: the same emulation engine Alacritty uses.
- **GPU rendering** through GSK (Vulkan or NGL).
- **Wayland native**.
- Built for **GNOME + NVIDIA** on Arch Linux.
- **Full Powerlevel10k, zsh and oh-my-zsh support**: glyphs are drawn aligned to the cell
  grid, so Nerd Font icons never drift out of place.

## Installation

Requirements: GTK 4.20+ and libadwaita 1.8+ (any recent distro), plus a Rust toolchain.

Install straight from GitHub with Cargo:

```sh
cargo install --git https://github.com/theb4rt/greyb4rt
```

Or build from a clone:

```sh
git clone https://github.com/theb4rt/greyb4rt
cd greyb4rt
cargo build --release
./target/release/greyb4rt
```

On Arch Linux you can build and install the package with the included `PKGBUILD`:

```sh
makepkg -si
```

The package installs the binary, the `.desktop` entry, the icons, the license and an
example config at `/usr/share/doc/greyb4rt/config.example.toml`.

The `ttf-jetbrains-mono-nerd` font is recommended (it is the default font).

## Configuration

The config file lives at:

```
~/.config/greyb4rt/config.toml
```

It is created automatically on first launch.

- `ctrl+shift+o` opens the config file.
- `ctrl+shift+r` reloads the config.

## Themes

Bundled themes:

- **Violet Void** (default)
- **Matrix**
- **Cyberpunk Neon**
- **Blood Moon**
- **Ghost Ice**
- **Amber CRT**

| Violet Void | Matrix |
|---|---|
| <img src="docs/screenshots/themes/violet-void.png" alt="Violet Void theme" width="420"> | <img src="docs/screenshots/themes/matrix.png" alt="Matrix theme" width="420"> |

You can create your own themes as TOML files in `~/.config/greyb4rt/themes/`. Available
fields: `name`, `background`, `foreground`, `palette` (16 colors), `cursor`,
`cursor_text`, `selection_background`, `selection_foreground`, `bold`, `titlebar`,
`accent`, `split_divider`, `search_background`, `search_foreground`,
`search_selected_background`, `search_selected_foreground`.

Example (`~/.config/greyb4rt/themes/my-theme.toml`):

```toml
name = "My Theme"
background = "#0a0014"
foreground = "#e6d6ff"
palette = [
  "#1a0f2a", "#ff3366", "#33ff99", "#ffcc33",
  "#6688ff", "#cc00ff", "#00ccff", "#d8c8f0",
  "#3a2a50", "#ff6688", "#66ffbb", "#ffdd66",
  "#88aaff", "#ee44ff", "#44ddff", "#ffffff",
]
cursor = "#ee44ff"
cursor_text = "#0a0014"
selection_background = "#3a0060"
selection_foreground = "#ffffff"
bold = "#ffffff"
titlebar = "#12001f"
accent = "#cc00ff"
split_divider = "#3a0060"
search_background = "#ffcc33"
search_foreground = "#0a0014"
search_selected_background = "#ee44ff"
search_selected_foreground = "#0a0014"
```

## Logo

The logo is a grey hat over a beard of code lines (grey hat hacker + greybeard). Its
colors can be changed live in **Settings → Appearance → Logo**: *Follow theme* or one of
the hacker palettes (Violet Void, Matrix, Green → Cyan, Toxic, Cyberpunk, Red team,
Blue team, Amber CRT, Synthwave).

**Use as system icon** also installs the chosen colors as your dock / app-grid icon (in
`~/.local/share/icons`; GNOME may need a log out / in to show it). In `config.toml`:

```toml
logo_palette = "violet-void"   # or "theme" to follow the current theme
logo_system_icon = false
```

## Interface: command bar, Control Center and Settings

- **Command bar** (center of the header bar, or `ctrl+shift+space`): fuzzy-search palette with every action, theme and the language switch. Enter runs; ↑/↓ navigate.
- **Control Center** (the **grey hat** button at the top right, or `ctrl+alt+space`): quick-action tiles, EN/ES switch, transparency, opacity slider, font size and a theme gallery with previews.
- **Settings** (`ctrl+,`): General (language, shell, integration, notifications), Appearance (theme, logo, monospace font, opacity, padding, cursor), Behavior (mouse, clipboard, scrolling), Advanced (GPU renderer, quick terminal, config file) and the Shortcuts list. Every change is saved to `config.toml`.

| Control Center | Settings |
|---|---|
| <img src="docs/screenshots/control-center.png" alt="Control Center with quick actions, appearance options and theme gallery" width="300"> | <img src="docs/screenshots/settings.png" alt="Settings window, General page" width="520"> |

## DEV mode (ctrl+shift+l)

A right-hand side panel (the neon `</>` button next to the hat) with four tabs:

| Profiles | Local AI |
|---|---|
| <img src="docs/screenshots/dev-profiles.png" alt="DEV panel, Profiles tab with Shell, Claude and Codex profiles" width="420"> | <img src="docs/screenshots/dev-local-ai.png" alt="DEV panel, Local AI tab with Ollama, LM Studio and llama.cpp engines" width="420"> |

- **Profiles**: command + environment variables + color. On first launch it detects your Claude accounts (`~/.claude` → *Claude · Personal*, each `~/.claude-*` → *Claude · <name>* with its `CLAUDE_CONFIG_DIR`) and Codex/Gemini/Aider/OpenCode if installed. Every pane opened with a profile gets a bar in its color and its name on the tab, so accounts never get mixed up. Opens in a new tab, to the right or below, in the current folder. `ctrl+alt+p` opens the quick picker.
- **Agents**: detects Claude/Codex/… running in any pane (even in background tabs) and shows whether it is *working* (spinner on the tab) or *needs you* (star + GNOME notification when it finishes its turn or asks for permission via bell / OSC 9 / OSC 777). Clicking the notification takes you to that pane.
- **Local AI**: a single tab for several engines: **Ollama**, **LM Studio**, **llama.cpp server** and your own OpenAI-compatible endpoints. It auto-detects which ones are running, their models and the VRAM in use. If Ollama is stopped there is a *Start* button; if it has no models, it suggests ones that fit in 8 GB and downloads them with a progress bar (always on your click).
  - **Chat** with attachments: last command + output (OSC 133 marks), selection or screen.
  - **Explain last command** (`ctrl+alt+e`).
  - **Text → command** (`ctrl+alt+i`): the command is **typed** at your prompt, never run on its own.
  - Code blocks in answers have a button to type them at the prompt.
- **Projects**: git repos under `~/Projects` with their branch. Click to open the project; the ▶ button opens a profile (e.g. Claude) right there. **Save this tab as workspace** remembers splits, folders, profiles and commands; opening the project restores the layout (`ctrl+alt+o`).

Everything is stored in `~/.config/greyb4rt/dev.toml` (commented example in `data/dev.example.toml`). It reloads live, and if it has a syntax error GR3YB4RT tells you and **does not overwrite it**.

## Modern terminal

- **Session**: when you reopen GR3YB4RT, last time's windows, tabs, splits, folders and profiles come back. Commands are **not** re-run (neither Claude nor watchers): each pane opens its shell in its folder. Turn it off in Settings or with `restore_session = false`. Stored in `~/.local/state/greyb4rt/session.toml`.
- **Reopen closed tab** (`ctrl+alt+z`): brings back the last 10 with their layout.
- **Drag and drop**: drop files on the terminal and their paths are pasted (quoted when needed).
- **Scrollbar**: thin overlay, visible while scrolling or on hover (`scrollbar = "never"` hides it).
- **Ligatures** (`->`, `=>`, `!=`) with JetBrains Mono / Fira Code. Can be turned off in Settings or with `font_features = "calt=0,liga=0"`. Stylistic sets work too (`"ss01"`).
- **Modern keyboard (Kitty protocol)**: when an app asks for it (nvim, helix, fish, Claude Code…) keys are sent unambiguously: `ctrl+i` ≠ `tab`, `shift+enter`, `ctrl+enter`, key release events, etc. Apps that don't ask keep getting the classic encoding.
- **Images in the terminal**: **Kitty** graphics protocol (PNG, RGB/RGBA, chunked, compressed, from file) and **Sixel**. Works with fastfetch, yazi, chafa, timg, viu, `magick … sixel:-`, ranger, etc. Images scroll with the text and `clear` removes them.
- **Copy mode** (`ctrl+alt+c`): move through the scrollback with vim keys: `h j k l`, `w b e`, `0 ^ $`, `gg G`, `H M L`, `ctrl+u/d`, `{ }`, `%`. `v` / `V` / `ctrl+v` select (normal, line, block), `y` copies and exits, `/` searches, `n N` jump between matches, `Esc` or `q` exits.
- **Hints** (`ctrl+alt+h`): labels the URLs, paths (`src/x.rs:12:5`), git hashes, IPs, emails and long numbers on screen. Type the label to **copy**, **Shift+label** to **open** (URL in the browser, folder in a new tab, file in `$EDITOR` in a split at the given line) and **Alt+label** to **type it at the prompt**.
- **SSH**: works with no setup (`TERM=xterm-256color`, which every server knows).

## Language

The interface is in **English by default**, with **Spanish** as a second option. Switch it
live from the Control Center (EN/ES), from Settings, or with `language = "es"` in
`config.toml`.

## Keyboard shortcuts

| Shortcut | Action |
|---|---|
| `ctrl+t` | New tab |
| `ctrl+w` | Close tab |
| `ctrl+tab` / `ctrl+shift+tab` | Next / previous tab |
| `ctrl+1` … `ctrl+9` | Go to tab N |
| `ctrl+shift+.` / `ctrl+shift+,` | Move tab |
| `ctrl+shift+d` | Split right |
| `ctrl+shift+e` | Split down |
| `ctrl+shift+x` | Close pane |
| `ctrl+shift+z` | Zoom pane |
| `ctrl+shift+equal` | Equalize pane sizes |
| `alt+arrows` | Move focus between panes |
| `alt+shift+arrows` | Resize pane |
| `ctrl+shift+c` / `ctrl+shift+v` | Copy / paste |
| `ctrl+shift+a` | Select all |
| `ctrl+=` / `ctrl+-` / `ctrl+0` | Increase / decrease / reset font size |
| `ctrl+shift+k` / `ctrl+shift+j` | Page up / down |
| `ctrl+shift+g` | Scroll to top |
| `shift+end` | Scroll to bottom |
| `ctrl+shift+p` / `ctrl+shift+n` | Previous / next prompt |
| `ctrl+shift+f` | Search |
| `ctrl+shift+f11` or `f11` | Fullscreen |
| `ctrl+shift+m` | Maximize |
| `ctrl+shift+h` | Hide title bar |
| `ctrl+shift+w` | New window |
| `ctrl+shift+b` | Toggle transparency |
| `ctrl+alt+=` / `ctrl+alt+-` | Opacity +5% / -5% |
| `ctrl+shift+t` | Theme picker |
| `ctrl+alt+]` / `ctrl+alt+[` | Next / previous theme |
| ``ctrl+` `` | Quick terminal (inside the app) |
| `ctrl+shift+o` | Open config |
| `ctrl+shift+r` | Reload config |

Interface shortcuts:

| Shortcut | Action |
|---|---|
| `ctrl+shift+space` | Command bar / palette |
| `ctrl+alt+space` | Control Center |
| `ctrl+,` | Settings |
| `ctrl+shift+l` | DEV panel |
| `ctrl+alt+p` | Open profile |
| `ctrl+alt+o` | Open project / workspace |
| `ctrl+alt+i` | AI: text → command |
| `ctrl+alt+e` | AI: explain last command |
| `ctrl+alt+z` | Reopen closed tab |
| `ctrl+alt+c` | Copy mode (vim) |
| `ctrl+alt+h` | Hints: copy / open URLs, paths, hashes… |

### Custom shortcuts

Shortcuts can be customized in the `[keybinds]` table of the config file, with a syntax
similar to Ghostty's. Use `"unbind"` to disable a shortcut.

## Quick terminal

GNOME on Wayland does not implement layer-shell, so GR3YB4RT cannot force the position of
the quick terminal window from outside the app. Options:

- Create a custom shortcut in GNOME Settings that runs `greyb4rt --quick`.
- Or run `greyb4rt --install-quick-shortcut`, which registers ``Ctrl+` `` as a shortcut in
  GNOME Settings.

## zsh integration

zsh integration is automatic:

- It is injected only into shells launched by GR3YB4RT, through `ZDOTDIR`.
- It **never** modifies `~/.zshrc` or `~/.zshenv`.
- It preserves `$?`, so Powerlevel10k keeps showing the last command's status correctly.
- It enables jumping between prompts (`ctrl+shift+p` / `ctrl+shift+n`) and shows
  notifications when a long command finishes.

Other shells work fine, just without these extras.

## NVIDIA

You can choose the GSK renderer in the config file:

```toml
renderer = "auto"   # "auto" | "vulkan" | "ngl" | "gl"
```

This sets the `GSK_RENDERER` variable. If you notice lag or tearing on NVIDIA, try `ngl`.

## Blur

GNOME/Mutter offers no blur protocol for applications. For a blurred background use the
**Blur my Shell** extension and its application blur option, adding the app-id
`dev.b4rt.Greyb4rt`.

## Command line

```
greyb4rt [-e cmd args...] [--working-directory DIR] [--quick] [--install-quick-shortcut] [--version] [--help]
```

| Option | Description |
|---|---|
| `-e cmd args...` | Run the given command instead of the shell |
| `--working-directory DIR` | Starting working directory |
| `--quick` | Open the quick terminal |
| `--install-quick-shortcut` | Register ``Ctrl+` `` in GNOME for the quick terminal |
| `--version` | Show the version |
| `--help` | Show the help |

## License

MIT. See [LICENSE](LICENSE).
