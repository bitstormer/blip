# Records --simple, --csv, and --json outputs in one GIF. Run via assets/record.sh
# (privacy mode keeps real ISP/IP/interface out of the published GIF).
#
#   vhs assets/demo-formats.tape

Output assets/demo-formats.gif

Set FontSize 14
Set Width 1240
Set Height 760
Set Padding 12
Set Theme "Catppuccin Mocha"
Set TypingSpeed 25ms
Set PlaybackSpeed 5

Hide
Type 'export PATH="$PWD/target/release:$PATH" && clear'
Enter
Sleep 400ms
Show

Type "blip --simple --no-save"
Enter
Sleep 18s

Type "blip --csv --no-save --privacy"
Enter
Sleep 18s

Type "blip --json --no-save --privacy"
Enter
Sleep 18s

Sleep 6s
