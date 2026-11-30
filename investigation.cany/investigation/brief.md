# Brief

**Question:** How does swkotor.exe (GOG, v1.03) choose, list and validate screen resolutions and aspect ratio, and what exact code/data would a mod change to allow every monitor resolution and correct 16:9?

**Purpose:** Modding: build a widescreen/resolution patcher tool for the person's own copy of the game

**Targets:**
- E:\Games\GOG\Star Wars - KotOR\swkotor.exe

**Constraints:**
- Never modify the game folder from the investigation; the tool patches only after the person chooses to, with a backup
- Static analysis only (nothing run)

**Done when:** Resolution list/validation code, ini keys, projection/FOV and GUI layout constants are located with addresses and documented in MECHANICS.md, and an egui patcher app builds.
