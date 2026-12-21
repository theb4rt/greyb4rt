//! Tiny UI translation layer: English (default) and Spanish.
//!
//! UI code calls `tr("English text")`; the Spanish table maps the English
//! source string to its translation. Unknown strings fall back to English.

use crate::state::state;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    En,
    Es,
}

impl Lang {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "es" | "es_es" | "spanish" | "español" | "espanol" => Lang::Es,
            _ => Lang::En,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Es => "es",
        }
    }
}

pub fn lang() -> Lang {
    Lang::parse(&state().config.borrow().language)
}

const ES: &[(&str, &str)] = &[
    // Modern terminal features
    ("Restore session", "Restaurar sesión"),
    ("Reopen last windows, tabs, splits and folders (commands are not re-run)", "Reabre ventanas, pestañas, splits y carpetas (no re-ejecuta comandos)"),
    ("Scrollbar", "Barra de scroll"),
    ("Thin overlay scrollbar, shown while scrolling", "Barra fina superpuesta, visible al desplazar"),
    ("Font ligatures", "Ligaduras de fuente"),
    ("Draw -> => != as joined glyphs (JetBrains Mono, Fira Code…)", "Dibuja -> => != como un solo glifo (JetBrains Mono, Fira Code…)"),
    ("No closed tabs to reopen", "No hay pestañas cerradas para reabrir"),
    ("Reopen closed tab", "Reabrir pestaña cerrada"),
    ("Copy mode (vim keys)", "Modo copia (teclas vim)"),
    ("Hints: copy URLs, paths, hashes…", "Hints: copiar URLs, rutas, hashes…"),
    ("COPY", "COPIA"),
    ("Logo", "Logo"),
    ("Follow theme", "Seguir al tema"),
    ("Logo colors", "Colores del logo"),
    ("The grey hat in the header bar", "El sombrero gris de la barra superior"),
    ("Use as system icon", "Usar como icono del sistema"),
    ("Dock and app grid. GNOME may need a log out / in to show it", "Dock y cuadrícula de apps. GNOME puede necesitar cerrar sesión para mostrarlo"),
    ("VISUAL", "VISUAL"),
    ("Not found", "No encontrado"),
    // DEV panel
    ("dev.toml has an error (not saved until fixed): {}", "dev.toml tiene un error (no se guarda hasta corregirlo): {}"),
    (" · split down", " · dividir abajo"),
    (" · split right", " · dividir derecha"),
    (" · workspace", " · workspace"),
    ("AI: explain last command", "IA: explicar último comando"),
    ("AI: text → command", "IA: texto → comando"),
    ("API key (optional)", "API key (opcional)"),
    ("Add endpoint", "Añadir endpoint"),
    ("Add profiles found on this machine", "Añadir los perfiles detectados en este equipo"),
    ("Agents", "Agentes"),
    ("An agent needs you", "Un agente te necesita"),
    ("Any OpenAI-compatible server: vLLM, LocalAI, Jan, a box on your LAN…", "Cualquier servidor compatible con OpenAI: vLLM, LocalAI, Jan, una máquina de tu red…"),
    ("Ask the local model…", "Pregunta al modelo local…"),
    ("Attach the last command and its output", "Adjuntar el último comando y su salida"),
    ("Attach the selected text", "Adjuntar el texto seleccionado"),
    ("Attach the visible screen", "Adjuntar la pantalla visible"),
    ("Base URL (e.g. http://127.0.0.1:8000)", "URL base (ej. http://127.0.0.1:8000)"),
    ("Chat", "Chat"),
    ("Chat in a terminal tab", "Chatear en una pestaña de terminal"),
    ("Choose an engine and a model first (Engines tab).", "Primero elige un motor y un modelo (pestaña Motores)."),
    ("Color", "Color"),
    ("Command (empty = shell)", "Comando (vacío = shell)"),
    ("Could not start Ollama: {}", "No se pudo iniciar Ollama: {}"),
    ("DEV panel", "Panel DEV"),
    ("Delete", "Eliminar"),
    ("Describe what you want, e.g. “find files over 100 MB here”", "Describe lo que quieres, ej. “buscar archivos de más de 100 MB aquí”"),
    ("Detect", "Detectar"),
    ("Down", "Abajo"),
    ("Download", "Descargar"),
    ("Download failed: {}", "Falló la descarga: {}"),
    ("Download more models", "Descargar más modelos"),
    ("Downloaded {}", "Descargado {}"),
    ("Duplicate", "Duplicar"),
    ("Edit", "Editar"),
    ("Edit profile", "Editar perfil"),
    ("Engines", "Motores"),
    ("Environment (KEY=value …)", "Entorno (CLAVE=valor …)"),
    ("Error: {}", "Error: {}"),
    ("Explain last", "Explicar último"),
    ("Explain what the last command did and its output, briefly.", "Explica brevemente qué hizo el último comando y su salida."),
    ("Filter projects…", "Filtrar proyectos…"),
    ("Folder (empty = current folder)", "Carpeta (vacío = carpeta actual)"),
    ("GPU memory · {} / {} GB used", "Memoria GPU · {} / {} GB usados"),
    ("Icon (Nerd Font glyph)", "Icono (glifo Nerd Font)"),
    ("Install: sudo pacman -S ollama (or ollama-cuda)", "Instalar: sudo pacman -S ollama (u ollama-cuda)"),
    ("Local AI", "IA local"),
    ("Local, private assistant. Attach the last command, a selection or the screen, or use “Explain last” (ctrl+alt+e) and “Text → command” (ctrl+alt+i).", "Asistente local y privado. Adjunta el último comando, una selección o la pantalla, o usa “Explicar último” (ctrl+alt+e) y “Texto → comando” (ctrl+alt+i)."),
    ("Name", "Nombre"),
    ("New conversation", "Nueva conversación"),
    ("New profile", "Nuevo perfil"),
    ("No agents running", "Ningún agente en marcha"),
    ("No model selected", "Ningún modelo seleccionado"),
    ("No model selected: open the DEV panel → Local AI", "Ningún modelo seleccionado: abre el panel DEV → IA local"),
    ("No models yet: download one (fits 8 GB)", "Aún no hay modelos: descarga uno (cabe en 8 GB)"),
    ("Open LM Studio → Developer → Start server", "Abre LM Studio → Developer → Start server"),
    ("Open a profile here", "Abrir un perfil aquí"),
    ("Open in a new tab", "Abrir en una pestaña nueva"),
    ("Open profile…", "Abrir perfil…"),
    ("Open project…", "Abrir proyecto…"),
    ("Open workspace", "Abrir workspace"),
    ("Profile not found: {}", "Perfil no encontrado: {}"),
    ("Profile: {}", "Perfil: {}"),
    ("Profiles", "Perfiles"),
    ("Projects", "Proyectos"),
    ("Refresh", "Actualizar"),
    ("Remembers the splits, folders, profiles and commands of the current tab", "Recuerda los splits, carpetas, perfiles y comandos de la pestaña actual"),
    ("Remove variables (space separated)", "Quitar variables (separadas por espacio)"),
    ("Right", "Derecha"),
    ("Roots: {} (edit project_roots in dev.toml)", "Raíces: {} (edita project_roots en dev.toml)"),
    ("Save", "Guardar"),
    ("Save this tab as workspace", "Guardar esta pestaña como workspace"),
    ("Saved workspace “{}”", "Workspace “{}” guardado"),
    ("Several lines: review and copy it yourself.", "Varias líneas: revísalo y cópialo tú."),
    ("Start Claude, Codex or any agent in a pane and it shows up here with its live state.", "Inicia Claude, Codex o cualquier agente en un panel y aparecerá aquí con su estado en vivo."),
    ("Start Ollama", "Iniciar Ollama"),
    ("Starting Ollama…", "Iniciando Ollama…"),
    ("Tab", "Pestaña"),
    ("Text → command", "Texto → comando"),
    ("The command is typed at your prompt. Review it, then press Enter yourself.", "El comando se escribe en tu prompt. Revísalo y pulsa Enter tú."),
    ("The last command failed. Explain why in a few lines and give the fix.", "El último comando falló. Explica por qué en pocas líneas y da la solución."),
    ("Thinking…", "Pensando…"),
    ("Type at the prompt (does not run it)", "Escribir en el prompt (no lo ejecuta)"),
    ("Workspace “{}” opened", "Workspace “{}” abierto"),
    ("Your turn", "Tu turno"),
    ("Your turn · {}", "Tu turno · {}"),
    ("idle", "en espera"),
    ("in VRAM", "en VRAM"),
    ("last cmd", "último cmd"),
    ("needs you", "te necesita"),
    ("offline", "apagado"),
    ("online", "activo"),
    ("screen", "pantalla"),
    ("selection", "selección"),
    ("shell", "shell"),
    ("starting…", "iniciando…"),
    ("working", "trabajando"),
    ("{} needs you", "{} te necesita"),
    ("{} new profiles", "{} perfiles nuevos"),
    ("⚠ Not local: prompts leave this machine", "⚠ No es local: los prompts salen de este equipo"),
    // Header / command bar
    ("New tab", "Nueva pestaña"),
    ("Command palette", "Paleta de comandos"),
    ("Control center", "Centro de control"),
    ("Type a command…", "Escribe un comando…"),
    ("No matching commands", "Sin comandos que coincidan"),
    // Control center
    ("Quick actions", "Acciones rápidas"),
    ("Split right", "Dividir derecha"),
    ("Split down", "Dividir abajo"),
    ("Search", "Buscar"),
    ("Fullscreen", "Pantalla completa"),
    ("New window", "Nueva ventana"),
    ("Quick terminal", "Quick terminal"),
    ("Appearance", "Apariencia"),
    ("Transparency", "Transparencia"),
    ("Opacity", "Opacidad"),
    ("Font size", "Tamaño de fuente"),
    ("Themes", "Temas"),
    ("Language", "Idioma"),
    ("Settings", "Ajustes"),
    ("Open config file", "Abrir archivo de config"),
    ("Reload config", "Recargar config"),
    ("About GR3YB4RT", "Acerca de GR3YB4RT"),
    // Palette entries
    ("Close tab", "Cerrar pestaña"),
    ("Close pane", "Cerrar panel"),
    ("Zoom pane", "Zoom del panel"),
    ("Equalize panes", "Igualar paneles"),
    ("Copy", "Copiar"),
    ("Paste", "Pegar"),
    ("Select all", "Seleccionar todo"),
    ("Toggle transparency", "Alternar transparencia"),
    ("Increase opacity", "Aumentar opacidad"),
    ("Decrease opacity", "Reducir opacidad"),
    ("Increase font size", "Agrandar fuente"),
    ("Decrease font size", "Achicar fuente"),
    ("Reset font size", "Fuente por defecto"),
    ("Next theme", "Tema siguiente"),
    ("Previous theme", "Tema anterior"),
    ("Theme picker", "Selector de temas"),
    ("Theme", "Tema"),
    ("Previous prompt", "Prompt anterior"),
    ("Next prompt", "Prompt siguiente"),
    ("Scroll to top", "Ir arriba"),
    ("Scroll to bottom", "Ir abajo"),
    ("Toggle maximize", "Alternar maximizar"),
    ("Toggle title bar", "Mostrar/ocultar barra de título"),
    ("Switch language to English", "Cambiar idioma a inglés"),
    ("Switch language to Spanish", "Cambiar idioma a español"),
    // Toasts / notifications
    ("Opacity {}%", "Opacidad {}%"),
    ("Theme: {}", "Tema: {}"),
    ("Config reloaded", "Configuración recargada"),
    ("Config error: {}", "Error en config: {}"),
    ("Could not open {}: {}", "No se pudo abrir {}: {}"),
    ("Language: English", "Idioma: español"),
    ("Saved", "Guardado"),
    ("✔ finished", "✔ terminado"),
    ("✘ exit code {}", "✘ código {}"),
    ("Quick terminal shortcut installed: Ctrl+`", "Atajo de quick terminal instalado: Ctrl+`"),
    ("Could not install shortcut: {}", "No se pudo instalar el atajo: {}"),
    // Search
    ("Find…", "Buscar…"),
    ("no matches", "sin resultados"),
    ("{} visible", "{} visibles"),
    // Theme picker
    ("Cancel", "Cancelar"),
    ("Apply", "Aplicar"),
    ("background {} · text {}", "fondo {} · texto {}"),
    (
        "Custom themes: ~/.config/greybart/themes/*.toml · ctrl+alt+] / ctrl+alt+[ to switch",
        "Temas propios: ~/.config/greybart/themes/*.toml · ctrl+alt+] / ctrl+alt+[ para cambiar",
    ),
    // About
    (
        "Hacker terminal in Rust for Arch + Wayland + GNOME + NVIDIA",
        "Terminal hacker en Rust para Arch + Wayland + GNOME + NVIDIA",
    ),
    // Settings dialog
    ("General", "General"),
    ("Shell", "Shell"),
    ("Command to run (empty = $SHELL)", "Comando a ejecutar (vacío = $SHELL)"),
    ("Shell integration", "Integración con el shell"),
    (
        "Prompt marks and working directory (zsh). Your dotfiles are never modified",
        "Marcas de prompt y directorio actual (zsh). Tus dotfiles nunca se modifican",
    ),
    ("Inherit working directory", "Heredar directorio actual"),
    ("New tabs and splits open in the current folder", "Pestañas y splits nuevos abren en la carpeta actual"),
    ("Notifications", "Notificaciones"),
    ("Notify when long commands finish", "Avisar cuando terminen comandos largos"),
    ("Only when the window is not focused", "Solo si la ventana no tiene el foco"),
    ("Minimum duration (seconds)", "Duración mínima (segundos)"),
    ("Font", "Fuente"),
    ("Font family", "Familia"),
    ("Window", "Ventana"),
    ("Background opacity (%)", "Opacidad del fondo (%)"),
    ("Unfocused split opacity (%)", "Opacidad de paneles sin foco (%)"),
    ("Horizontal padding", "Margen horizontal"),
    ("Vertical padding", "Margen vertical"),
    ("Tabs at the bottom", "Pestañas abajo"),
    ("Applies to new windows", "Se aplica a ventanas nuevas"),
    ("Cursor", "Cursor"),
    ("Cursor style", "Estilo del cursor"),
    ("Block", "Bloque"),
    ("Bar", "Barra"),
    ("Underline", "Subrayado"),
    ("Blinking cursor", "Cursor parpadeante"),
    ("Text", "Texto"),
    ("Bold is bright", "Negrita en colores brillantes"),
    ("Behavior", "Comportamiento"),
    ("Mouse & clipboard", "Ratón y portapapeles"),
    ("Copy on select", "Copiar al seleccionar"),
    ("Right click pastes", "Clic derecho pega"),
    ("Hide mouse while typing", "Ocultar ratón al escribir"),
    ("Scroll speed", "Velocidad de scroll"),
    ("Scrollback lines", "Líneas de historial"),
    ("Advanced", "Avanzado"),
    ("GPU renderer", "Renderizador GPU"),
    ("Requires restart · try NGL if you see lag on NVIDIA", "Requiere reiniciar · prueba NGL si notas lag en NVIDIA"),
    ("Automatic", "Automático"),
    ("Quick terminal height (%)", "Altura de la quick terminal (%)"),
    ("Hide when focus is lost", "Ocultar al perder el foco"),
    ("Install GNOME shortcut (Ctrl+`)", "Instalar atajo de GNOME (Ctrl+`)"),
    ("Runs `greybart --quick` from anywhere", "Ejecuta `greybart --quick` desde cualquier sitio"),
    ("Install", "Instalar"),
    ("Config file", "Archivo de config"),
    ("Open", "Abrir"),
    ("Shortcuts", "Atajos"),
    ("Edit them in the [keybinds] section of config.toml", "Edítalos en la sección [keybinds] de config.toml"),
    ("English", "Inglés"),
    ("Spanish", "Español"),
];

/// Translate an English UI string to the active language.
pub fn tr(en: &'static str) -> &'static str {
    if lang() == Lang::En {
        return en;
    }
    ES.iter().find(|(k, _)| *k == en).map(|(_, v)| *v).unwrap_or(en)
}

/// Translate a template and fill `{}` placeholders in order.
pub fn trf(en: &'static str, args: &[&dyn std::fmt::Display]) -> String {
    let mut out = String::new();
    let mut parts = tr(en).split("{}");
    if let Some(first) = parts.next() {
        out.push_str(first);
    }
    for (i, part) in parts.enumerate() {
        if let Some(a) = args.get(i) {
            out.push_str(&a.to_string());
        }
        out.push_str(part);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_duplicate_keys_and_placeholders_match() {
        for (i, (k, v)) in ES.iter().enumerate() {
            assert!(!ES[..i].iter().any(|(k2, _)| k2 == k), "duplicate key {k}");
            assert_eq!(k.matches("{}").count(), v.matches("{}").count(), "placeholders in {k}");
        }
    }

    #[test]
    fn lang_parse() {
        assert_eq!(Lang::parse("es"), Lang::Es);
        assert_eq!(Lang::parse("EN"), Lang::En);
        assert_eq!(Lang::parse("whatever"), Lang::En);
    }
}
