# Glitch Arena

A real-time multiplayer 2D Neon Cyber Top-Down Shooter built in **Full Rust** (`axum` + `tokio` WebSocket authoritative server, Rust WASM + HTML5 Canvas2D client).

## Architecture

- **`shared/`**: Shared arena constants, symmetric obstacle definitions, collision/line-of-sight helpers, nickname sanitization, and WebSocket message protocol (`ClientMsg` / `ServerMsg`).
- **`server/`**: Authoritative 30 Hz game loop (`axum` + `tokio`), WebSocket room broadcasting, AI bot combatants, spawn shield, dash, arena power-ups (`Heal`, `Overclock`), kill feed, and static file serving from `client/dist`.
- **`client/`**: Rust compiled to WebAssembly (`wasm32-unknown-unknown` via `trunk`) with 60 FPS state interpolation, neon glow Canvas2D rendering, hit/kill/dash particle effects, screen shake, damage vignette, procedural Web Audio synth, and live leaderboard/kill feed HUD.

## Controls

- **Move**: `W A S D` or Arrow Keys
- **Aim & Fire**: Mouse + Left Click
- **Dash**: `Space` or `Shift`
- **Mute Audio**: `M`

## Quick Start (Local)

### Prerequisites

- Rust (`rustup`) with target `wasm32-unknown-unknown`:
  ```powershell
  rustup target add wasm32-unknown-unknown
  ```
- `trunk` (WASM web bundler):
  ```powershell
  cargo install trunk
  ```

### Build & Run

1. Build the WASM client:
   ```powershell
   cd client
   trunk build
   cd ..
   ```
2. Run the game server:
   ```powershell
   cargo run -p server
   ```
3. Open `http://127.0.0.1:3000` in one or more browser tabs.
