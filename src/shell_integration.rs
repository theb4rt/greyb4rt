//! zsh shell integration via ZDOTDIR injection (like Ghostty).
//!
//! The scripts are embedded in the binary and written to
//! `$XDG_DATA_HOME/greybart/shell-integration/zsh/` at launch. Only shells
//! started by GR3YB4RT see them; the user's dotfiles are never touched.
//! Other shells (bash, fish...) simply run without integration.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

const ZSHENV: &str = include_str!("../shell-integration/zsh/zshenv.zsh");
const INTEGRATION: &str = include_str!("../shell-integration/zsh/greybart-integration.zsh");

fn integration_dir() -> Option<PathBuf> {
    dirs::data_dir().map(|d| d.join("greybart/shell-integration/zsh"))
}

fn write_if_changed(path: &Path, content: &str) -> std::io::Result<()> {
    if std::fs::read_to_string(path).ok().as_deref() != Some(content) {
        std::fs::write(path, content)?;
    }
    Ok(())
}

fn install() -> Option<PathBuf> {
    let dir = integration_dir()?;
    std::fs::create_dir_all(&dir).ok()?;
    write_if_changed(&dir.join(".zshenv"), ZSHENV).ok()?;
    write_if_changed(&dir.join("greybart-integration.zsh"), INTEGRATION).ok()?;
    Some(dir)
}

/// Add the env vars that make `shell` load the integration. No-op for non-zsh shells.
pub fn inject(shell: &str, env: &mut HashMap<String, String>) {
    let is_zsh = Path::new(shell).file_name().is_some_and(|n| n == "zsh");
    if !is_zsh {
        return;
    }
    let Some(dir) = install() else {
        log::warn!("could not install zsh shell integration");
        return;
    };
    if let Ok(orig) = std::env::var("ZDOTDIR") {
        env.insert("GREYBART_ZDOTDIR_ORIG".into(), orig);
    }
    let dir = dir.to_string_lossy().into_owned();
    env.insert("GREYBART_SHELL_INTEGRATION_DIR".into(), dir.clone());
    env.insert("ZDOTDIR".into(), dir);
}
