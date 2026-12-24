# Third-Party Notices

**HYPERPORT** (`Hyperport.exe` and `HyperportLauncher.exe`) is distributed under the **GNU General Public License v3.0 or later (GPL-3.0-or-later)**. See [LICENSE](../../LICENSE) and [NOTICE](NOTICE).

## Upstream Compatibility Projects

- **VODKA & VODKA RDNA** (`skuza-oss/vodka`): GPL-3.0-or-later.
- **MiniXS & MiniXS-Launcher** (`Androtim/MiniXS`, `Androtim/MiniXS-Launcher`): GPL-3.0-or-later.
- **Larp & Larp-AMD** (`larpcity/larp`): GPL-3.0-or-later.
- **Revive, Tequila, OceanDrive & MFG-Unlocker**: Integrated compatibility thunks, DSP/audio improvements, and optional frame-generation runtime support.

## Bundled Third-Party Components & Licenses

All workspace third-party C/C++ library notices live in `third-party/` and `licenses/`:

- **D3D12 Memory Allocator (D3D12MA):** MIT License (`licenses/D3D12MA-LICENSE.txt`, `licenses/D3D12MA-NOTICES.txt`).
- **VI-Ultrawide (`crates/larp-ultrawide`):** See `licenses/VI-Ultrawide-CREDITS.txt`.
- **DirectX 12 Agility SDK (`D3D12/D3D12Core.dll` 1.620.2):** Proprietary redistributable from Microsoft (`SHA-256: 70A6D47D335B4A15180544C01A35B84474522A369DC582D85FE057313A3AEAA0` verified against `scripts/get-runtimes.ps1`).
- **Cargo & npm Dependencies:** Declarative manifests pinned in `Cargo.lock` and `launcher/package.json` / `launcher/src-tauri/Cargo.toml` (MIT / Apache-2.0 / Zlib / BSD / MPL-2.0 compatible with GPL-3.0-or-later).

## Optional Proprietary Upscaling / SDK Runtimes

Hyperport does NOT bundle proprietary NVIDIA DLSS / Streamline, AMD FidelityFX FSR, Intel XeSS, or MFG-Unlocker binaries into the GPL source repository. `scripts/get-runtimes.ps1` and the Launcher's **Runtimes** tab verify pinned SHA-256 checksums when installing optional runtime DLLs into `%APPDATA%\Zetra\Launcher\dlls\` or alongside `Hyperport.exe`.
