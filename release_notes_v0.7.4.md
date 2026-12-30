## Highlights

- Knight arrows now render as a single connected L-shape (two squares along the long leg, then a clean 90-degree turn) without corner gaps or overlapping transparency, both on the live board and in exported GIF clips.
- Move classification and accuracy were refined: Forced moves are now tracked separately from Best moves, Brilliant (`!!`) and sacrifice detection handle stalemate, short forced-mate, discovered-attack, and repeated declined sacrifice cases more accurately, and Blunder detection now catches major evaluation collapses and undefended queen-capturable pins.
- Classification config moved to v4, with scaled time budgets for Deep and Custom review presets so higher-depth analyses can reach their target depth.
- Batch Summary highlights now display a dedicated carousel of all Brilliant moves found in the batch (hidden when none exist).
- Added a refresh button for re-fetching recent games, a collapsible **More details** section in the review panel, and a quick list picker for classic Showcase games with player avatars and ratings.

## Windows Warning Note

Windows SmartScreen may show a warning when running `rukh.exe`. This happens because the executable is unsigned (there is no paid code-signing certificate). Click **More info** then **Run anyway** to launch the app.
