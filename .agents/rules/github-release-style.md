# GitHub Release Style

When creating or publishing any GitHub release:
- Keep the release notes simple and minimal.
- Write in first person ("I").
- Include highlights only (do not list every change).
- Include a short note explaining why Windows SmartScreen shows a warning (the executable is unsigned because I do not have a paid code-signing certificate; users can click "More info" -> "Run anyway").
- Strictly exclude personal user data (`*.json`, `*.bak`, `*.txt`, `*.log`) from packaged archives.
