<p align="center">
  <img src="docs/assets/banner.png" alt="Vane" width="100%">
</p>

<p align="center">
  <a href="https://vane.sadaani.com"><img alt="Website" src="https://img.shields.io/badge/website-vane.sadaani.com-2DD4BF?style=for-the-badge&labelColor=0B0F14"></a>
  <a href="https://vane.sadaani.com/roadmap"><img alt="Alpha 0.1" src="https://img.shields.io/badge/Vane-0.1_Alpha-14B8A6?style=for-the-badge&labelColor=0B0F14"></a>
  <a href="https://vane.sadaani.com/servers"><img alt="Servers" src="https://img.shields.io/badge/live_servers-auto--scaled_100p-38BDF8?style=for-the-badge&labelColor=0B0F14"></a>
  <a href="https://vane.sadaani.com/learn"><img alt="Playground" src="https://img.shields.io/badge/try-VaneBit_playground-F59E0B?style=for-the-badge&labelColor=0B0F14"></a>
</p>

<p align="center">
  <img alt="Rust" src="https://img.shields.io/badge/Rust-000000?style=flat-square&logo=rust&logoColor=white">
  <img alt="Bevy" src="https://img.shields.io/badge/Bevy_0.20-232326?style=flat-square&logo=bevy&logoColor=white">
  <img alt="WebAssembly" src="https://img.shields.io/badge/WebAssembly-654FF0?style=flat-square&logo=webassembly&logoColor=white">
  <img alt="Vulkan" src="https://img.shields.io/badge/Vulkan-AC162C?style=flat-square&logo=vulkan&logoColor=white">
  <img alt="wgpu" src="https://img.shields.io/badge/wgpu-30-2DD4BF?style=flat-square">
  <img alt="oxijolt" src="https://img.shields.io/badge/oxijolt-f64_physics-F97316?style=flat-square">
  <img alt="MoonBit" src="https://img.shields.io/badge/MoonBit-1.0-3B82F6?style=flat-square">
  <img alt="QUIC" src="https://img.shields.io/badge/iroh-QUIC-0EA5E9?style=flat-square">
  <img alt="License" src="https://img.shields.io/badge/AGPLv3-+_Wasm_exception-7C3AED?style=flat-square">
</p>

# Vane

**Vane is a game engine and multiplayer platform where worlds load in seconds, run in a sandbox, and can be hosted on any machine.**
You write gameplay once in **VaneBit** (lowering 1:1 to MoonBit/Wasm), publish it, and anyone with the native Vane client can join. No installs per game, no trust required.

## Screenshots (`0.1 Alpha`)

### Client Hub (`rust-glass` — Liquid Glass ON vs Solid & Color Themes)
<p align="center">
  <img src="docs/assets/v12_client_glass_slate.png" alt="Vane Client Hub with Liquid Glass enabled (Slate theme)" width="49%">
  <img src="docs/assets/v12_client_solid_cobalt.png" alt="Vane Client Hub with Solid mode enabled (Cobalt theme)" width="49%">
</p>

### Vane VANTAGE Studio (Opaque Solid Docks + Selective Refractive Floating Chrome)
<p align="center">
  <img src="docs/assets/v12_vantage_scene_glass.png" alt="Vane VANTAGE Scene workspace with solid docks and refractive viewport pills" width="49%">
  <img src="docs/assets/v12_vantage_popover_cobalt.png" alt="Vane VANTAGE Appearance popover with live Cobalt color theme" width="49%">
</p>

### Refractive 6-Tab `Shift+Tab` In-Game Overlay & *Vane: Voidbreaker* (`Pre-Alpha`)
<p align="center">
  <img src="docs/assets/v12_overlay_voice_glass.png" alt="In-game overlay Voice tab refracting live 3D gameplay" width="32%">
  <img src="docs/assets/v12_overlay_messages_glass.png" alt="In-game overlay E2EE Messages tab in Cobalt theme" width="32%">
  <img src="docs/assets/v12_voidbreaker_stats_hud.png" alt="Vane: Voidbreaker (Pre-Alpha) HUD with single-line glass stats pill" width="32%">
</p>

## What is in here

| | |
|---|---|
| 🚀 **Native Client Hub** | `rust-glass` desktop hub for Linux & Windows with toggleable real Liquid Glass, 6 Color Themes (**Slate** default), zero clutter, and live server directory. |
| 🪟 **Real Refractive Overlay** | `glass.wgsl` (`heonny/egui-glass` MIT port on `wgpu 30`) `Shift+Tab` overlay with **Session**, **Messages** (E2EE), **Voice**, **Stats** (corner FPS/Full Stats pill), **Clips**, and **Settings**. |
| 🛡️ **Safe by default** | Every world is a signed WebAssembly module inside an OS-level jail (Landlock + seccomp / Windows LPAC + Job Object). |
| 🧰 **Vane VANTAGE** | Windowed Bevy `0.20` + `egui_dock` IDE with 5 streamlined workspaces, solid readable docks, refractive floating viewport chrome, lightmap baker, and AI MCP co-pilot. |
| ⚡ **Auto-Scaling Servers** | Elastic dedicated server pool: once a server reaches its configured cap (**default `100` players**), the Control Plane automatically spins up a fresh instance (`#2`, `#3`, …) and drains idle overflow down. |
| 🎮 **Vane: Voidbreaker (`Pre-Alpha`)** | Open-source flagship world: endless procedural space sandbox with seamless planet entry, walkable ship interiors, and 60 Hz rollback netcode. |

<p align="center">
  <img src="docs/assets/vantage-teal.png" alt="VANTAGE" height="34">
  &nbsp;&nbsp;&nbsp;
  <img src="docs/assets/vanebit-teal.png" alt="VaneBit" height="34">
</p>

## Quick start

```bash
git clone https://github.com/sadaanis/Vane.git
cd Vane

# Launch the Vane Client Hub (Linux)
cargo build --release -p vane-client-linux
./target/release/vane-client-linux

# Jump straight into Vane: Voidbreaker (Pre-Alpha)
./target/release/vane-client-linux --voidbreaker

# Launch Vane VANTAGE Studio IDE
cargo build --release -p vane-vantage-linux
./target/release/vane-vantage-linux

# Run a dedicated server daemon (default 100-player cap)
cargo build --release -p vane-server-linux
./target/release/vane-server-linux --serve --world voidbreaker --max-players 100
```

On Windows, build `vane-client-windows`, `vane-vantage-windows`, or `vane-server-windows` instead. Requires a recent stable Rust toolchain and a Vulkan (or DX12) capable GPU.

Quality gates run across every milestone:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check licenses advisories
```

## Status & Versioning

- **Vane Engine & Platform:** **`0.1 Alpha`** (Pre-Alpha `0.01–0.09` complete — Phases 1–49 shipped; see the [live roadmap](https://vane.sadaani.com/roadmap)).
- **Vane: Voidbreaker:** **`Pre-Alpha` (`v0.09-pre-alpha`)** — playable core loop with active iteration.
- **Interactive Playground:** Try VaneBit live in your browser at [vane.sadaani.com/learn](https://vane.sadaani.com/learn).

## Repository map

```text
Vane/
├─ Vane/core/        Engine crates shared by every platform (single source of truth)
├─ Linux/            Linux client, dedicated server (--serve) and VANTAGE entry points
├─ Windows/          Windows client, dedicated server and VANTAGE entry points
├─ docs/             README assets and project documents
├─ CLA.md            Contributor license agreement
└─ WASM-RUNTIME-EXCEPTION.md
```

## Companion repositories

| Repo | What it is | License |
|---|---|---|
| [**Vane**](https://github.com/sadaanis/Vane) (this repo) | Engine, client, server, VANTAGE (`0.1 Alpha`) | AGPLv3 + Wasm Runtime Exception |
| [**vane-sdk**](https://github.com/sadaanis/vane-sdk) | WIT contracts, MoonBit/Rust SDKs, starter kit | MIT or Apache-2.0 |
| [**vane-voidbreaker**](https://github.com/sadaanis/vane-voidbreaker) | Flagship game (`Pre-Alpha`) | MIT or Apache-2.0 |

Games and mods you build with the SDK are yours. The Wasm Runtime Exception means guest code is not pulled under the AGPL.

## Credits

Starfighter model by **JazOone** and raider model by **Jungle Jim**, both CC-BY-4.0. Glass shader math adapted from MIT-licensed `heonny/egui-glass`. Full attribution lives in the [Voidbreaker repo](https://github.com/sadaanis/vane-voidbreaker/blob/main/ATTRIBUTIONS.md).
