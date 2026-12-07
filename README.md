# Rukh - Offline Chess Analyzer (Rust)

![Rukh Preview](assets/preview.png)

Lightweight desktop chess analyzer built with `eframe/egui`, `shakmaty`, and `resvg`.

## Features
- Built-in **Rukh Lite** engine (PeSTO evaluation, PVS, transposition table, null-move, LMR, quiescence) for instant analysis on any hardware.
- Automatic hardware detection (`AVX2` / `BMI2` / cores) and one-click download of the official **Stockfish** binary.
- Parallel game review across multiple worker threads with move classification (`Brilliant`, `Great`, `Best`, `Excellent`, `Good`, `Inaccuracy`, `Mistake`, `Miss`, `Blunder`), accuracy %, and ACPL.
- Import games from **Lichess** (username, URL, or ID), **Chess.com** (username), or **PGN / FEN**.
- Large, crisp SVG piece sets downloaded from Lichess and rasterized at exact square DPI, plus 7 board themes.
- Unique tools: **Control Heatmap**, **Opponent Threat Arrow**, **Sharpness / Only-Move (!)** detector, and **Time-Trouble** error correlation.

## Run (Windows)
- Double-click `run_rukh.bat` to launch the app.
- Double-click `build_release.bat` to compile the optimized release binary.
- Double-click `bench_engine.bat` to benchmark the built-in engine.

## Attributions
- Chess piece SVG sets (`cburnett`, `merida`, `california`, etc.) are fetched from [lichess-org/lila](https://github.com/lichess-org/lila) (CC BY-SA / respective piece licenses).
- ECO opening book is fetched from [lichess-org/chess-openings](https://github.com/lichess-org/chess-openings) (CC0).
