# Records the headless CLI mode for the README. Run via assets/record.sh
# (privacy mode keeps real ISP/IP/interface out of the published GIF).
#
#   vhs assets/demo-cli.tape

Output assets/demo-cli.gif

Set FontSize 15
Set Width 1240
Set Height 620
Set Padding 12
Set Theme "Catppuccin Mocha"
Set TypingSpeed 30ms
Set PlaybackSpeed 2

Hide
Type "./target/release/blip --cli --privacy --no-save --theme catppuccin"
Enter
Sleep 400ms
Show

# Live ping -> download -> upload logging, then the BLIP SUMMARY box.
Sleep 24s
Sleep 3s
