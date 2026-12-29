## Rukh v0.5.0

Major update featuring the Expected Points evaluation model, full custom-position & variation analysis, refined game review UI, multi-account starred players, and numerous stability fixes.

### Highlights & New Features
- **Expected Points Evaluation System (V3)**:
  - Configurable `ClassificationConfig` with `Expected Points`, `Strict`, `Standard`, `Lichess`, and `Relaxed` presets plus live `Accuracy Decay (k)` and `Volatility Weight Ratio` sliders.
  - Added per-move `ep_before`, `ep_after`, and `ep_loss` tracking with stricter accuracy scoring (`k = 0.056`, `50/50` weighted + harmonic blend).
  - Full-depth move review (`Limits::depth(depth)`) without premature movetime cutoffs, plus instant evaluation of custom/explored moves.
  - Improved sacrifice detection in SEE: prevents false **Brilliant** flags on discovered attacks/checks winning higher-value pieces, while properly recognizing genuine king-side sacrifices (e.g. `Nxh6+`).
- **Streamlined Review & Batch UI**:
  - Sleek full-width animated **Reviewing** banner sliding smoothly beneath the top bar (with engine logo, inline progress, `Pause`, and red `Cancel Review` button), eliminating UI overlap in windowed mode.
  - **Back / Forward** navigation history linked to mouse side buttons (`Extra1` / `Extra2`) and top `Back` button returning cleanly to the games list during review.
  - Simplified **Batch Summary** screen with flash-card KPIs, browsable **Highlights** carousel, and automatic skipping of already-reviewed games.
  - **Depth change confirmation** dialog when opening an already-reviewed game at a different depth.
  - Multi-account **Starred Players** across supported platforms with star SVG icons and right-click `Delete` context menu.
  - High-contrast visible slider rails across the entire app, updated playful bold font, crisp Lichess knight SVG, updated Stockfish logo, new waving red pennant **Resign** SVG, and animated red king-square badge on resignation/timeout.
  - Game-end sound on reaching the final move before resignation/timeout, larger captured pieces and material advantage numbers, and removal of redundant `Draw` button / `Critical moments` list / extra card badges.
- **Training, Reliability & Bug Fixes**:
  - Fixed puzzle double rating penalty, index stability on `add_unique`, full solution legality validation, turn alignment, and manual `Next Puzzle` control in Speed Drill.
  - Fixed `MoveTree::play_move` legality guard (prevents out-of-sync crash), `has_any_variation`, `[FEN]` export, and `BoardAction::CancelPremoves`.
  - Fixed NNUE scaling, `qsearch` delta pruning, `FastBoard` capacity (`320`), UCI fallback line handling, and channel disconnect guards.
  - Strictly excludes personal user data (`*.json` / `*.bak` / `*.txt` / `*.log`) from the packaged release.

### Installation (Windows x64)
1. Download `Rukh-v0.5.0-windows-x64.zip` and extract it to any folder.
2. Run `rukh.exe` (or `Run Rukh.bat`).
3. Optionally enable internet access in **Settings -> General** to download compatible UCI engines, puzzles, and opening databases.
