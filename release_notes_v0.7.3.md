## Highlights

- I tightened the sacrifice and Brilliant (`!!`) detection rules to cut down false positives and properly handle edge cases like desperados, forced defenses, repeated declined sacrifices, underpromotions, and pinned recapturers.
- I added a **Reset Board** button in **Analyze Board** to quickly return to the starting position.
- I added browser deep-link support (`rukh://import?...`) along with a lightweight `browser_extension` and `register_protocol.bat` so you can open Lichess and Chess.com games directly in Rukh.

## Windows Warning Note

Windows SmartScreen may show a warning when you run `rukh.exe`. This happens because the executable is unsigned (I do not have a paid code-signing certificate). Click **More info** then **Run anyway** to launch the app.
