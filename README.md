# Rukh - Chess Analyzer in Rust

![Rukh Preview](assets/preview.png)

Lightweight desktop chess analyzer built with `eframe/egui`, `shakmaty`, and `resvg`.

## Features

* **Analyze instantly:** Rukh Lite, our own chess engine, was built as part of this app. It's included out of the box and works on any computer.* **Get stronger analysis:** The app checks your hardware and downloads the right version of Stockfish, a powerful chess engine, in one click.
* **Review your games:** See how accurate you played and how good each move was, from "Brilliant" to "Blunder". The app uses several processor threads to review faster.
* **Import your games:** Bring them in from Lichess or Chess.com, or paste a game (PGN) or position (FEN).
* **Customize the look:** Choose from sharp piece sets and 7 board themes.
* **Learn more from each game:**
  * See which squares each side controls.
  * Spot what your opponent is threatening.
  * Find critical moments where only one move works.
  * See whether your mistakes happen when you're low on time.

## Privacy and Offline Use

* **Your analysis stays on your device:** Game reviews and engine analysis run entirely on your computer.
* **Internet is optional:** It's only used to import games, load player pictures, download the engine, openings and piece sets, and get AI explanations through Groq.
* **You're in control:** You can decline internet access on first launch, or change it anytime in **Settings > Online & Privacy**.

## Credits

* Chess piece designs come from [Lichess](https://github.com/lichess-org/lila) (CC BY-SA or each set's own license).
* Opening names come from the [Lichess openings database](https://github.com/lichess-org/chess-openings) (CC0).
