# GR3YB4RT zsh integration: OSC 133 prompt marks + OSC 7 working directory.
# Compatible with Powerlevel10k / oh-my-zsh: hooks preserve $? so prompt
# status segments keep working, and nothing is printed during startup.
[[ -n "${_GREYB4RT_INTEGRATED-}" ]] && return
typeset -g _GREYB4RT_INTEGRATED=1
typeset -gi _greyb4rt_cmd_running=0

autoload -Uz add-zsh-hook

_greyb4rt_precmd() {
  local ret=$?
  if (( _greyb4rt_cmd_running )); then
    builtin printf '\e]133;D;%s\a' "$ret"
    _greyb4rt_cmd_running=0
  fi
  local p="${PWD//\%/%25}"
  p="${p// /%20}"
  builtin printf '\e]7;file://%s%s\a' "${HOST}" "$p"
  builtin printf '\e]133;A\a'
  return $ret
}

_greyb4rt_preexec() {
  _greyb4rt_cmd_running=1
  builtin printf '\e]133;C\a'
}

add-zsh-hook precmd _greyb4rt_precmd
add-zsh-hook preexec _greyb4rt_preexec
