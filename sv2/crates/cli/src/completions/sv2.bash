# bash completion for sv2, printed by: sv2 host completions bash
#
# Install: put this line in ~/.bashrc (or ~/.bash_profile)
#   eval "$(sv2 host completions bash)"
#
# sv2 itself says what fits: this asks it at each TAB. It runs on the
# /bin/bash 3.2 of macOS as well as a newer bash, with or without the
# bash-completion package.

_sv2() {
    local line=${COMP_LINE:0:COMP_POINT}
    local -a words=()
    # The words before the cursor. sv2's names have no spaces or quotes, so
    # splitting at blanks is enough.
    read -r -a words <<<"$line"
    local cur=""
    if [[ -n $line && $line != *[[:space:]] && ${#words[@]} -gt 0 ]]; then
        cur=${words[${#words[@]}-1]}
        unset "words[$((${#words[@]} - 1))]"
    fi
    local out
    out=$(command sv2 host completions complete "${words[@]:1}" "$cur" 2>/dev/null) || return 0
    COMPREPLY=()
    local kind=${out%%$'\n'*}
    local rest=""
    [[ $out == *$'\n'* ]] && rest=${out#*$'\n'}
    # files: leave COMPREPLY empty, and bash's own (-o default) completes a
    # path.
    [[ $kind == words ]] || return 0
    # bash splits a word at '=' (COMP_WORDBREAKS) and replaces only what
    # follows the last one, so the candidates lose what comes before it.
    local strip=""
    if [[ $cur == *=* && $COMP_WORDBREAKS == *=* ]]; then
        strip=${cur%"${cur##*=}"}
    fi
    local c
    while IFS= read -r c; do
        [[ -n $c && $c == "$cur"* ]] || continue
        c=${c#"$strip"}
        # Registered with -o nospace, so the space is added here, except
        # after a word ending in '=', whose value follows it. (compopt,
        # which could say this per word, is not in bash 3.2.)
        if [[ $c == *= ]]; then
            COMPREPLY+=("$c")
        else
            COMPREPLY+=("$c ")
        fi
    done <<<"$rest"
    # Nothing fits: no paths either, where bash can be told so.
    if [[ ${#COMPREPLY[@]} -eq 0 ]] && type compopt >/dev/null 2>&1; then
        compopt +o default 2>/dev/null
    fi
    return 0
}

complete -o default -o nospace -F _sv2 sv2
