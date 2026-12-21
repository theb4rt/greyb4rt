# GR3YB4RT shell-integration bootstrap.
# Installed at runtime as $XDG_DATA_HOME/greyb4rt/shell-integration/zsh/.zshenv
# and loaded only inside GR3YB4RT via ZDOTDIR. It restores the user's ZDOTDIR,
# sources their own .zshenv, then loads the hooks for interactive shells.
# The user's dotfiles are never modified.
if [[ -n "${GREYB4RT_ZDOTDIR_ORIG-}" ]]; then
  export ZDOTDIR="$GREYB4RT_ZDOTDIR_ORIG"
else
  unset ZDOTDIR
fi
unset GREYB4RT_ZDOTDIR_ORIG

if [[ -r "${ZDOTDIR:-$HOME}/.zshenv" ]]; then
  source "${ZDOTDIR:-$HOME}/.zshenv"
fi

if [[ -o interactive && -r "${GREYB4RT_SHELL_INTEGRATION_DIR-}/greyb4rt-integration.zsh" ]]; then
  source "$GREYB4RT_SHELL_INTEGRATION_DIR/greyb4rt-integration.zsh"
fi
