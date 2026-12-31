# Commercial Standalone Server License Exception

**Project Vane** core runtime crates under `Vane/core/` (excluding MIT/Apache-2.0 crates under `Vane/sdk/` and `Vane/voidbreaker/`) are licensed under the **GNU Affero General Public License v3.0 or later (`AGPL-3.0-or-later`)** together with the Vane Wasm Runtime Exception.

As an additional permission under Section 7 of AGPLv3, copyright holders of Project Vane grant licensees who hold a valid **Commercial Standalone Server Agreement** (or who distribute standalone games built with `vane-export-cli` using an authorized commercial license) the right to statically or dynamically link `vane-server-app` and its supporting runtime crates into proprietary standalone game binaries and dedicated servers **without** being required to disclose the licensee's own game code, VaneBit (`.vbt`) scripts, assets, or native Rust standalone escape-hatch crates under AGPLv3.

## Scope & Conditions
1. **Engine Modifications:** Any modifications made directly to Project Vane's own AGPLv3 core engine crates remain subject to AGPLv3 unless explicitly covered by a separate written agreement.
2. **Stock Client Compatibility:** Standalone or forked servers invoking this exception must maintain the split WIT boundary (`vane:game-client@0.5.0` / `vane:game-server@0.5.0`) so server-private logic is never leaked into untrusted client bundles.
3. **UGC & Wasm Guests:** User-generated content and creator scripts authored in **VaneBit (`.vbt`)** and compiled to sandboxed WebAssembly remain owned entirely by their creators under the existing Wasm Runtime Exception.
