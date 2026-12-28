# The README demo. Run demo/record.sh to record it; see demo/README.md.

Output demo.gif

Require now

Set Shell bash
Set FontSize 20
Set Width 1100
Set Height 620
Set Padding 24
Set Theme "Catppuccin Mocha"
Set TypingSpeed 60ms

# Start the two fake players, and keep job notices off the screen.
Hide
Type `set +m; export PS1='\[\e[35m\]❯\[\e[0m\] '; cd "$(mktemp -d)"` Enter
Type "python3 $DEMO/fakeplayer.py spotify Spotify Playing $DEMO/covers &" Enter
Type "python3 $DEMO/fakeplayer.py vlc 'VLC media player' Paused $DEMO/covers &" Enter
Sleep 1s
Type "clear" Enter
Show

Type "now" Sleep 400ms Enter
Sleep 2.5s

Type "now list" Sleep 400ms Enter
Sleep 2.5s

Type "now artwork -o '{artist} - {album}.{ext}'" Sleep 400ms Enter
Sleep 2.5s

Hide
Type "clear" Enter
Show

Type "now next" Sleep 400ms Enter
Sleep 300ms
Type "now seek 1:30" Sleep 400ms Enter
Sleep 300ms
Type "now" Sleep 400ms Enter
Sleep 2.5s

Type "now -p vlc status --json | jq -r .title" Sleep 400ms Enter
Sleep 2.5s

# Change the players a moment after `now watch` starts.
Hide
Type "(sleep 3; now pause; sleep 1.5; now -p vlc play; sleep 1.5; now -p spot next) >/dev/null 2>&1 &" Enter
Type "clear" Enter
Show

Type "now watch" Sleep 400ms Enter
Sleep 7s
Ctrl+C
Sleep 1.5s
