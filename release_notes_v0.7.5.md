## Highlights

- Tightened **Blunder (`??`)** classification so evaluation drops alone no longer trigger a Blunder. A move is now marked as a Blunder only when it loses a piece (directly, indirectly, or in the PV), creates an undefended pin capturable by the enemy queen, allows or blows a forced checkmate, or stalemates a winning position; other large drops are classified as **Miss**, **Inaccuracy**, or **Mistake**.
- Fixed indirect **Brilliant (`!!`)** false positives caused by pinned pieces (such as `Rad1` pinning a pawn to the enemy queen), while preserving real sacrifices uncovered when escaping an attack on a smaller piece (such as Torre's `25. Bf6!!`).
- Added 4 classic games with Brilliant sacrifices to the **Showcase** using existing player portraits:
  - Torre vs Lasker (1925) — The Windmill (`25. Bf6!!`)
  - Morphy vs Anderssen (1858) — Paris (`9. Nd5!!`)
  - Capablanca vs Marshall (1918) (`15... Nxf2!!`, `16... Bg4!`)
  - Rubinstein vs Lasker (1909) (`16... Rxe3!`, `17. Rxc6+!`)

## Windows Warning Note

Windows SmartScreen may show a warning when running `rukh.exe`. This happens because the executable is unsigned (there is no paid code-signing certificate). Click **More info** then **Run anyway** to launch the app.
