# GR3YB4RT

Emulador de terminal escrito en Rust, con estética hacker y pensado para el escritorio
moderno de Linux.

## Qué es GR3YB4RT

- **Rust + GTK4 / libadwaita**: interfaz nativa de GNOME.
- **Núcleo VT de `alacritty_terminal`**: el mismo motor de emulación que usa Alacritty.
- **Renderizado por GPU** a través de GSK (Vulkan o NGL).
- **Nativo de Wayland**.
- Hecho para **GNOME + NVIDIA** sobre Arch Linux.
- **Compatibilidad total con Powerlevel10k, zsh y oh-my-zsh**: los glifos se dibujan
  alineados a la rejilla de celdas, así que los iconos de Nerd Font nunca se desalinean.

## Instalación

Compilar directamente con Cargo:

```sh
cargo build --release
./target/release/greybart
```

O construir e instalar el paquete en Arch Linux con el `PKGBUILD` incluido:

```sh
makepkg -si
```

El paquete instala el binario, la entrada `.desktop`, los iconos, la licencia y un
ejemplo de configuración en `/usr/share/doc/greybart/config.example.toml`.

Se recomienda la fuente `ttf-jetbrains-mono-nerd` (fuente por defecto).

## Configuración

El fichero de configuración está en:

```
~/.config/greybart/config.toml
```

Se crea automáticamente en el primer arranque.

- `ctrl+shift+o` abre el fichero de configuración.
- `ctrl+shift+r` recarga la configuración.

## Temas

Temas incluidos:

- **Violet Void** (por defecto)
- **Matrix**
- **Cyberpunk Neon**
- **Blood Moon**
- **Ghost Ice**
- **Amber CRT**

Puedes crear temas propios como ficheros TOML en `~/.config/greybart/themes/`. Campos
disponibles: `name`, `background`, `foreground`, `palette` (16 colores), `cursor`,
`cursor_text`, `selection_background`, `selection_foreground`, `bold`, `titlebar`,
`accent`, `split_divider`, `search_background`, `search_foreground`,
`search_selected_background`, `search_selected_foreground`.

Ejemplo (`~/.config/greybart/themes/mi-tema.toml`):

```toml
name = "Mi Tema"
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

## Interfaz: barra de comandos, Control Center y Ajustes

- **Barra de comandos** (centro de la cabecera, o `ctrl+shift+space`): paleta con búsqueda difusa de todas las acciones, temas y el cambio de idioma. Enter ejecuta; ↑/↓ navegan.
- **Control Center** (botón del **sombrero gris** arriba a la derecha, o `ctrl+alt+space`): acciones rápidas en mosaicos, interruptor EN/ES, transparencia, deslizador de opacidad, tamaño de fuente y galería de temas con vista previa.
- **Ajustes** (`ctrl+,`): General (idioma, shell, integración, notificaciones), Apariencia (tema, fuente monoespaciada, opacidades, márgenes, cursor), Comportamiento (ratón, portapapeles, scroll), Avanzado (renderizador GPU, quick terminal, archivo de config) y la lista de Atajos. Cada cambio se guarda en `config.toml`.

## Modo DEV (ctrl+shift+l)

Panel lateral derecho (botón neón `</>` junto al sombrero) con cuatro pestañas:

- **Perfiles**: comando + variables de entorno + color. En el primer arranque detecta tus cuentas de Claude (`~/.claude` → *Claude · Personal*, cada `~/.claude-*` → *Claude · <nombre>* con su `CLAUDE_CONFIG_DIR`) y Codex/Gemini/Aider/OpenCode si están instalados. Cada panel abierto con un perfil lleva una barra de su color y su nombre en la pestaña, para no confundir cuentas. Abre en pestaña, a la derecha o abajo, en la carpeta actual. `ctrl+alt+p` abre el selector rápido.
- **Agentes**: detecta Claude/Codex/… corriendo en cualquier panel (incluso en pestañas de fondo) y muestra si está *trabajando* (spinner en la pestaña) o *te necesita* (estrella + notificación de GNOME cuando termina su turno o pide permiso por campana / OSC 9 / OSC 777). Clic en la notificación → te lleva a ese panel.
- **IA local**: una sola pestaña para varios motores: **Ollama**, **LM Studio**, **llama.cpp server** y endpoints propios compatibles con OpenAI. Autodetecta cuáles están activos, sus modelos y la VRAM usada. Si Ollama está apagado, botón *Iniciar*; si no tiene modelos, sugiere los que caben en 8 GB y los descarga con barra de progreso (siempre con tu clic).
  - **Chat** con adjuntos: último comando + salida (marcas OSC 133), selección o pantalla.
  - **Explicar último comando** (`ctrl+alt+e`).
  - **Texto → comando** (`ctrl+alt+i`): el comando se **escribe** en tu prompt, nunca se ejecuta solo.
  - Los bloques de código de las respuestas tienen botón para escribirlos en el prompt.
- **Proyectos**: repos git de `~/Projects` con su rama. Clic abre el proyecto; el botón ▶ abre un perfil (p. ej. Claude) directamente ahí. **Guardar esta pestaña como workspace** recuerda splits, carpetas, perfiles y comandos; al abrir el proyecto se restaura el layout (`ctrl+alt+o`).

Todo se guarda en `~/.config/greybart/dev.toml` (ejemplo comentado en `data/dev.example.toml`). Se recarga en vivo, y si tiene un error de sintaxis GR3YB4RT lo avisa y **no lo sobrescribe**.

## Terminal moderna

- **Sesión**: al reabrir GR3YB4RT vuelven las ventanas, pestañas, splits, carpetas y perfiles de la última vez. Los comandos **no** se re-ejecutan (ni Claude ni watchers): cada panel abre su shell en su carpeta. Se desactiva en Ajustes o con `restore_session = false`. Se guarda en `~/.local/state/greybart/session.toml`.
- **Reabrir pestaña cerrada** (`ctrl+alt+z`): recupera las últimas 10 con su layout.
- **Arrastrar y soltar**: suelta archivos sobre la terminal y se pegan sus rutas (con comillas si hace falta).
- **Barra de scroll** fina superpuesta, visible al desplazar o al pasar el ratón (`scrollbar = "never"` para ocultarla).
- **Ligaduras** (`->`, `=>`, `!=`) con JetBrains Mono / Fira Code. Desactivables en Ajustes o con `font_features = "calt=0,liga=0"`. También acepta sets estilísticos (`"ss01"`).
- **Teclado moderno (protocolo Kitty)**: cuando una app lo pide (nvim, helix, fish, Claude Code…) las teclas se envían sin ambigüedad: `ctrl+i` ≠ `tab`, `shift+enter`, `ctrl+enter`, eventos de soltar tecla, etc. Las apps que no lo piden siguen recibiendo lo de siempre.
- **Imágenes en la terminal**: protocolo de gráficos de **Kitty** (PNG, RGB/RGBA, por trozos, comprimido, desde archivo) y **Sixel**. Funciona con fastfetch, yazi, chafa, timg, viu, `magick … sixel:-`, ranger, etc. Las imágenes se desplazan con el texto y `clear` las borra.
- **Modo copia** (`ctrl+alt+c`): moverse por el historial con teclas de vim: `h j k l`, `w b e`, `0 ^ $`, `gg G`, `H M L`, `ctrl+u/d`, `{ }`, `%`. `v` / `V` / `ctrl+v` seleccionan (normal, líneas, bloque), `y` copia y sale, `/` busca, `n N` saltan entre resultados, `Esc` o `q` sale.
- **Hints** (`ctrl+alt+h`): marca con letras las URLs, rutas (`src/x.rs:12:5`), hashes de git, IPs, emails y números largos que hay en pantalla. Escribe la letra para **copiar**, **Mayús+letra** para **abrir** (URL en el navegador, carpeta en pestaña nueva, archivo en `$EDITOR` en un split en la línea indicada) y **Alt+letra** para **escribirlo en el prompt**.
- **SSH**: funciona sin configurar nada (`TERM=xterm-256color`, que todos los servidores conocen).

## Idioma

La interfaz está en **inglés por defecto** y en **español** como segunda opción. Se cambia en vivo desde el Control Center (EN/ES), desde Ajustes o con `language = "es"` en `config.toml`.

## Atajos de teclado

| Atajo | Acción |
|---|---|
| `ctrl+t` | Nueva pestaña |
| `ctrl+w` | Cerrar pestaña |
| `ctrl+tab` / `ctrl+shift+tab` | Pestaña siguiente / anterior |
| `ctrl+1` … `ctrl+9` | Ir a la pestaña N |
| `ctrl+shift+.` / `ctrl+shift+,` | Mover pestaña |
| `ctrl+shift+d` | Dividir a la derecha |
| `ctrl+shift+e` | Dividir hacia abajo |
| `ctrl+shift+x` | Cerrar panel |
| `ctrl+shift+z` | Zoom del panel |
| `ctrl+shift+equal` | Igualar tamaños de paneles |
| `alt+flechas` | Mover el foco entre paneles |
| `alt+shift+flechas` | Redimensionar panel |
| `ctrl+shift+c` / `ctrl+shift+v` | Copiar / pegar |
| `ctrl+shift+a` | Seleccionar todo |
| `ctrl+=` / `ctrl+-` / `ctrl+0` | Aumentar / reducir / restablecer tamaño de fuente |
| `ctrl+shift+k` / `ctrl+shift+j` | Página arriba / abajo |
| `ctrl+shift+g` | Ir al principio |
| `shift+end` | Ir al final |
| `ctrl+shift+p` / `ctrl+shift+n` | Prompt anterior / siguiente |
| `ctrl+shift+f` | Buscar |
| `ctrl+shift+f11` o `f11` | Pantalla completa |
| `ctrl+shift+m` | Maximizar |
| `ctrl+shift+h` | Ocultar barra de título |
| `ctrl+shift+w` | Nueva ventana |
| `ctrl+shift+b` | Activar / desactivar transparencia |
| `ctrl+alt+=` / `ctrl+alt+-` | Opacidad +5% / -5% |
| `ctrl+shift+t` | Selector de temas |
| `ctrl+alt+]` / `ctrl+alt+[` | Tema siguiente / anterior |
| ``ctrl+` `` | Terminal rápida (dentro de la app) |
| `ctrl+shift+o` | Abrir configuración |
| `ctrl+shift+r` | Recargar configuración |

### Atajos personalizados

Los atajos se pueden personalizar en la tabla `[keybinds]` del fichero de configuración,
con una sintaxis similar a la de Ghostty. Usa `"unbind"` para desactivar un atajo.

Atajos de la interfaz:

| Atajo | Acción |
|---|---|
| `ctrl+shift+space` | Barra / paleta de comandos |
| `ctrl+alt+space` | Control Center |
| `ctrl+,` | Ajustes |
| `ctrl+shift+l` | Panel DEV |
| `ctrl+alt+p` | Abrir perfil |
| `ctrl+alt+o` | Abrir proyecto / workspace |
| `ctrl+alt+i` | IA: texto → comando |
| `ctrl+alt+e` | IA: explicar último comando |
| `ctrl+alt+z` | Reabrir pestaña cerrada |
| `ctrl+alt+c` | Modo copia (vim) |
| `ctrl+alt+h` | Hints: copiar / abrir URLs, rutas, hashes… |

## Terminal rápida

GNOME en Wayland no implementa layer-shell, así que GR3YB4RT no puede forzar la posición de
la ventana de la terminal rápida desde fuera de la aplicación. Opciones:

- Crear un atajo personalizado en la configuración de GNOME que ejecute `greybart --quick`.
- O ejecutar `greybart --install-quick-shortcut`, que registra ``Ctrl+` `` como atajo en la
  configuración de GNOME.

## Integración con zsh

La integración con zsh es automática:

- Se inyecta solo en las shells lanzadas por GR3YB4RT, mediante `ZDOTDIR`.
- **Nunca** modifica `~/.zshrc` ni `~/.zshenv`.
- Conserva `$?`, así que Powerlevel10k sigue mostrando correctamente el estado del último
  comando.
- Permite saltar entre prompts (`ctrl+shift+p` / `ctrl+shift+n`) y muestra
  notificaciones cuando termina un comando largo.

Otras shells funcionan sin problema, simplemente sin estas funciones extra.

## NVIDIA

En el fichero de configuración puedes elegir el renderizador de GSK:

```toml
renderer = "auto"   # "auto" | "vulkan" | "ngl" | "gl"
```

Este valor establece la variable `GSK_RENDERER`. Si notas lag o tearing con NVIDIA, prueba
con `ngl`.

## Desenfoque (blur)

GNOME/Mutter no ofrece un protocolo de desenfoque para las aplicaciones. Para conseguir
fondo desenfocado usa la extensión **Blur my Shell** y su opción de desenfoque de
aplicaciones, añadiendo el app-id `dev.b4rt.Greybart`.

## Línea de comandos

```
greybart [-e cmd args...] [--working-directory DIR] [--quick] [--install-quick-shortcut] [--version] [--help]
```

| Opción | Descripción |
|---|---|
| `-e cmd args...` | Ejecuta el comando indicado en lugar de la shell |
| `--working-directory DIR` | Directorio de trabajo inicial |
| `--quick` | Abre la terminal rápida |
| `--install-quick-shortcut` | Registra ``Ctrl+` `` en GNOME para la terminal rápida |
| `--version` | Muestra la versión |
| `--help` | Muestra la ayuda |

## Licencia

MIT. Consulta el fichero [LICENSE](LICENSE).
