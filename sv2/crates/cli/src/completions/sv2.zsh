#compdef sv2
# zsh completion for sv2, printed by: sv2 host completions zsh
#
# Install, either:
#   sv2 host completions zsh > "${fpath[1]}/_sv2"     # then start a new shell
#   source <(sv2 host completions zsh)                # in ~/.zshrc, after compinit
#
# sv2 itself says what fits: this asks it at each TAB.

_sv2() {
    local -a reply spaced unspaced
    local line
    # The words before the cursor without sv2, unquoted, and the one typed.
    reply=("${(@f)$(command sv2 host completions complete \
        "${(@Q)words[2,CURRENT-1]}" "${(Q)words[CURRENT]}" 2>/dev/null)}")
    case ${reply[1]} in
        files)
            _files
            return
            ;;
        words) ;;
        *) return 1 ;;
    esac
    for line in "${(@)reply[2,-1]}"; do
        [[ -n $line ]] || continue
        # A word that ends in '=' takes its value after it, with no space.
        if [[ $line == *= ]]; then
            unspaced+=("$line")
        else
            spaced+=("$line")
        fi
    done
    local ret=1
    (( ${#spaced} )) && compadd -a spaced && ret=0
    (( ${#unspaced} )) && compadd -S '' -a unspaced && ret=0
    return $ret
}

if [[ ${funcstack[1]} == _sv2 ]]; then
    # Autoloaded from fpath: complete now.
    _sv2 "$@"
else
    # Sourced: register.
    compdef _sv2 sv2
fi
