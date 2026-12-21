# GR3YB4RT shell-integration bootstrap.
# Installed at runtime as $XDG_DATA_HOME/greybart/shell-integration/zsh/.zshenv
# and loaded only inside GR3YB4RT via ZDOTDIR. It restores the user's ZDOTDIR,
# sources their own .zshenv, then loads the hooks for interactive shells.
# The user's dotfiles are never modified.
if [[ -n "${GREYBART_ZDOTDIR_ORIG-}" ]]; then
  export ZDOTDIR="$GREYBART_ZDOTDIR_ORIG"
else
  unset ZDOTDIR
fi
unset GREYBART_ZDOTDIR_ORIG

if [[ -r "${ZDOTDIR:-$HOME}/.zshenv" ]]; then
  source "${ZDOTDIR:-$HOME}/.zshenv"
fi

if [[ -o interactive && -r "${GREYBART_SHELL_INTEGRATION_DIR-}/greybart-integration.zsh" ]]; then
  source "$GREYBART_SHELL_INTEGRATION_DIR/greybart-integration.zsh"
fi
