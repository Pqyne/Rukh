## Rukh v0.6.0

In this release, I focused on making Rukh feel like a tighter, faster, and more consistent desktop app.

### Highlights
- I redesigned the Windows title bar with a custom frameless Rukh header and vector window controls.
- I locked the board dimensions across modes by moving the Analysis toggles into the side panel, so the board no longer shrinks in Analyze Board.
- I isolated workspace modes properly so controls like `takeback` only appear during an active Play vs Engine game.
- I added session persistence (window size, position, last game), close confirmation during active reviews/games, drag-and-drop for `.pgn` and `.fen`, Undo/Redo for the free board and position editor, and a `F1` shortcuts modal.
- I improved startup speed, multi-display scaling, and fixed several crash/evaluation edge cases while expanding the opening book.

### Install (Windows x64)
1. Download `Rukh-v0.6.0-windows-x64.zip` and extract it anywhere.
2. Run `rukh.exe`.
