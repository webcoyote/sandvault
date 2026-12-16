# fish completion for sv2, printed by: sv2 host completions fish
#
# Install:
#   sv2 host completions fish > ~/.config/fish/completions/sv2.fish
#
# sv2 itself says what fits: this asks it at each TAB.

function __sv2_complete
    # The words before the cursor, without sv2, and the one being typed.
    set -l words (commandline -opc)
    set -l current (commandline -ct)
    set -l reply (command sv2 host completions complete $words[2..-1] "$current" 2>/dev/null)
    or return
    switch "$reply[1]"
        case files
            __fish_complete_path "$current"
        case words
            # fish adds no space after a word that ends in '='.
            printf '%s\n' $reply[2..-1]
    end
end

complete -c sv2 -f -a '(__sv2_complete)'
