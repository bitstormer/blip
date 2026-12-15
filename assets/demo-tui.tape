# Records the interactive TUI for the README. Run via assets/record.sh
# so that assets/demo.db is seeded first.
#
#   vhs assets/demo-tui.tape

Output assets/demo-tui.gif

Set FontSize 15
Set Width 1240
Set Height 720
Set Padding 12
Set Theme "Catppuccin Mocha"
Set TypingSpeed 30ms
Set PlaybackSpeed 2

Hide
Type "./target/release/blip --privacy --theme catppuccin --db assets/demo.db"
Enter
# Let the TUI render and async network metadata populate before recording starts.
Sleep 3s
Show

Sleep 1.5s

# Briefly showcase the Latency & Jitter trends toggle, then return to Speed Trends.
Type "t"
Sleep 1.5s
Type "t"
Sleep 1s

# Kick off a live speed test and let the live braille waveform & phases animate.
Type "r"
Sleep 22s

# Inspect a run in the detail modal, step through rows, then close and exit cleanly.
Enter
Sleep 3s
Right
Sleep 1.5s
Enter
Sleep 700ms
Hide
Type "q"
Sleep 300ms
