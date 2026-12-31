# Red Alert Reborn — Phase 4 (Classic Sidebar, Cameos, Real Maps & IMA ADPCM Audio)

Offline-only Android Native (`Kotlin` + `Jetpack Compose`) + `Rust` JNI project that reads original Red Alert 2 assets **read-only** via **Bring Your Own Files (BYOF)**.

- **Zero copyrighted EA assets** are included in this repository or built APK.
- **Zero `.exe` or `.dll` files** are imported or executed.
- **Zero network permissions** are requested in Phases 1–4.

## Build APK with GitHub Actions

Push this repository to GitHub and open the **Actions** tab → **Build Android APK (Phase 4)**.
The workflow installs JDK 17, Gradle 8.10.2, Android NDK, Rust (`aarch64-linux-android`), and `cargo-ndk`, runs all Rust unit tests (`MIX`, `TMP`, `VXL/HVA`, deterministic `sim`/`A*`, `IMA ADPCM`), compiles `libra2_reborn.so`, builds `app-debug.apk`, and uploads it as `red-alert-reborn-phase4-arm64-debug-apk`.

## Phase 1–4 Scope

- **Phase 1:** Read-only SAF ZIP/folder importer (ZIP Slip safe), clean-room Westwood `MIX` parser (Blowfish-ECB + SHA-1 + LMD), `INI` / `CSF` inspector.
- **Phase 2:** Clean-room `Format5` (`LZO1X-1`), 6-bit VGA `.pal`, 60×30 isometric `TMP`, and `SHP` decoders; touch pan/zoom **Map Viewer** and pixel-crisp **SHP Sprite Viewer**.
- **Phase 3:** Clean-room `VXL/HVA` Z-buffered isometric renderer + deterministic integer RTS engine (`256 leptons/cell`, `SplitMix64`, `FNV-1a`, real `rules.ini` loader, integer `A*`, economy, AI).
- **Phase 4:**
  - **`audio.rs`**: Clean-room Microsoft/Westwood `IMA ADPCM (0x0011)` & PCM WAV decoder for `theme.mix` music and `language.mix -> audio.mix` SFX/EVA voices.
  - **`cameo.rs`**: Real `60×48` sidebar icon decoder from `language.mix -> cameo.mix` with `cache.mix -> cameo.pal`.
  - **`sim.rs`**: Real `.map` terrain/obstacle/`[Waypoints]` loader from `multi.mix` + live radar minimap renderer (`render_minimap_rgba`).
  - **`Phase4Screens.kt`**: Classic RA2 **Sidebar UI** (`ClassicPlayScreen` with radar tap commands, cameo build slots, progress bars, and SFX feedback) + offline **Audio & Music Player** (`AudioPlayerScreen`).

## Next Phase (Not Yet Built)

- **Phase 5:** Optional online Lockstep multiplayer via Cloudflare Workers / Durable Objects and Supabase (using `sim.rs` `state_hash()` for desync detection).
