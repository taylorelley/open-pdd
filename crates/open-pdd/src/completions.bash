_open_pdd() {
  local cur prev cmd words w
  cur="${COMP_WORDS[COMP_CWORD]}"
  prev="${COMP_WORDS[COMP_CWORD-1]}"
  case "$prev" in
    --gate) COMPREPLY=($(compgen -W "@GATES@" -- "$cur")); return ;;
    --prover) COMPREPLY=($(compgen -W "@PROVERS@" -- "$cur")); return ;;
    --config|-c|--path|--out) COMPREPLY=($(compgen -f -- "$cur")); return ;;
  esac
  for w in "${COMP_WORDS[@]:1:COMP_CWORD-1}"; do
    case "$w" in @ALTERNATIVES@) cmd="$w"; break ;; esac
  done
  words="--config --help --version @COMMANDS@"
  case "$cmd" in
@CASES@
  esac
  COMPREPLY=($(compgen -W "$words" -- "$cur"))
  case "$cmd" in explain|completions|help|profiles|qualify|"") ;; *) COMPREPLY+=($(compgen -d -- "$cur")) ;; esac
}
complete -F _open_pdd open-pdd
