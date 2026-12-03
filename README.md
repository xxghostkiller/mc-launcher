# MC Nightshift

**[Download Nightshift and the optimized engine for Windows x64](https://github.com/xxghostkiller/mc-launcher/releases/latest/download/MC-Launcher-Windows-x64.zip)** · [Source code](https://github.com/xxghostkiller/mc-launcher) · [Community results](https://github.com/xxghostkiller/mc-launcher/issues?q=is%3Aissue%20label%3Abenchmark) · [Can my PC run it?](#can-my-pc-run-it)

MC Nightshift launches the **Dense City** edition of the VIctory compatibility layer. The Windows ZIP contains both programs. Choose **40%** for performance or **50%** for a sharper image, with PC FidelityFX, 1080p output requested and frame generation off.

## First-time setup

You need your own complete, authorized Xbox Series game folder, the AMD upscaler and compatible **BCPack texture format tables**. Check that you have the format tables before setting up Dense City.

1. **Extract the ZIP.** In Downloads, right-click **MC-Launcher-Windows-x64.zip → Extract All → Extract**. Open **MC-Nightshift.exe** inside the extracted folder. It finds the included **victory-maximum-dense.exe** on a fresh setup. If an older emulator is selected, use **Change setup → Emulator → Choose folder** and select the new folder.
2. **Choose your game.** Select the local folder containing **game_scarlett_master.exe**, **shaders.rpf**, and the rest of your game data. A console store purchase alone does not provide an extracted folder on Windows. [Official game page](https://www.rockstargames.com/VI)
3. **Choose the upscaler.** If this row needs a file, download AMD’s DLL, click **Pick file**, and select **amd_fidelityfx_upscaler_dx12.dll**. Leave it in that location for subsequent launches. [Download AMD’s upscaler (55 MiB)](https://raw.githubusercontent.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/v2.4.0/Kits/FidelityFX/signedbin/amd_fidelityfx_upscaler_dx12.dll) · [AMD file details](https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/blob/v2.4.0/Kits/FidelityFX/signedbin/amd_fidelityfx_upscaler_dx12.dll)
4. **Choose the texture format tables.** Click **Pick table file** and select your authorized local **bcpack-tables.bin**. When the launcher shows **Nightshift Dense City is selected**, click **Play**.

![Nightshift setup with the bundled engine and local file selectors](images/first-launch.png)

### Texture format tables

Dense City needs the exact BCPack tables to decode textures. The upstream project explicitly excludes those constants from its code license. Supply an authorized local copy. Nightshift can also find it beside the engine or at the path set by `VICTORY_BCPACK_TABLES`. It checks the file before enabling Play. A player without the tables cannot complete Dense City setup. [Engine distribution notes](https://github.com/xxghostkiller/mc-launcher/blob/v1.3.0/engine/docs/asset-policy.md)

Expected size **77,982 bytes** · SHA-256 `1f1d4760419202bb5672f0c428ce51e456b5d08fbaec8f371d043fd94e01c36b`

**If Windows reports a missing VCRUNTIME or MSVCP DLL**, open Microsoft’s x64 installer, select **Install** or **Repair**, then reopen Nightshift. [Microsoft x64 runtime](https://aka.ms/vc14/vc_redist.x64.exe)

**Already use a compatible standalone emulator?** **Change setup** lets you keep using it with Nightshift. For a launcher-only download, use the separate executable on the release page. [All downloads](https://github.com/xxghostkiller/mc-launcher/releases/latest)

## What Dense City changes

This build carries the V4 Dense Trial background graphics-pipeline preparation, upload batching and targeted waits. The launcher selects the city profile for the matching engine, and the engine learns pipeline history from the player’s own sessions. The partial-heap experiment stays disabled in normal play. These features have no verified minimum FPS across PCs.

New players start with fresh data under `%LOCALAPPDATA%\MC Launcher\runtime\DenseCity`. After the game creates a recognized graphics settings file, the next launch applies the city graphics values once and keeps the original as `settings.xml.before-nightshift` when changes are made. Existing creator-side trial installations keep their own profile. Each player supplies their own saves, if any.

## Can my PC run it?

| Part | What to look for |
| --- | --- |
| **System RAM** | **16 GB is the lowest tested** on earlier creator builds. They ran, but Windows had to page heavily to disk and city driving stuttered. **32 GB or more is recommended.** Below 16 GB is unverified. |
| **Graphics memory** | **8 GB or more of dedicated VRAM** is recommended. On a laptop, check the dedicated GPU. Shared GPU memory uses system RAM. |
| **GPU features** | Direct3D 12 with **Shader Model 6.6** and **mesh shaders**, exposed by your GPU driver. |
| **Rest of the PC** | Windows 11 x64, an Intel or AMD processor with **AVX2**, a compatible graphics driver, and an SSD. |

**Closest matches to development hardware:** the creator played on an **RTX 4070 Laptop 8 GB** with an **i7-13650HX and 40 GB RAM**. The upstream VIctoryUnified 5.0.2 developers used a **desktop RTX 4060 8 GB** and **32 GB RAM**. Dense-city FPS can vary even on the creator’s machine. [Upstream requirements and test rig](https://github.com/Keel62155/VIctoryUnified/blob/5.0.2/README.md#system-requirements)

**Other GPUs that may run it:** examples include a GeForce **RTX 2070**, desktop **RTX 3060 12 GB**, Radeon **RX 6800**, and Intel **Arc A770 16 GB**. Check the exact model’s VRAM and driver support. These examples have no Nightshift gameplay benchmark here. [NVIDIA specs](https://www.nvidia.com/en-us/geforce/graphics-cards/compare/) · [AMD GPU capabilities](https://gpuopen.com/rdna2/) · [Intel Arc graphics guide](https://www.intel.com/content/www/us/en/developer/articles/guide/arc-a-series-gaming-api-developer-optimization.html)

**Find your specs:** press **Ctrl + Shift + Esc → Performance**. Select **Memory** for system RAM. Select your dedicated **GPU** for the model and **Dedicated GPU memory** capacity. Nightshift’s **Can my PC run it?** button opens these instructions.

## Record and share a drive

1. Select **Measure a 60-second drive with F8** before Play. Let the game warm up, then press **F8** with the game in focus as you enter a busy area. Drive for one minute and keep Nightshift open until it confirms completion. Players using the older local Dense Trial profile should exit the game normally to finish its report.
2. Select **Share my result**, review the preview and add your hardware or a scene description if you wish. **Open GitHub draft** opens the preview in your browser. Click **Create** on GitHub to post it. Your raw logs, file paths, saves and caches stay on your PC. [Community results](https://github.com/xxghostkiller/mc-launcher/issues?q=is%3Aissue%20label%3Abenchmark)

## Build from source

The public source includes the C# launcher in `launcher/`, the Rust engine in `engine/`, and the scripts that produce the Windows download. The engine starts from the creator’s Dense Trial revision `b1d1a9f8e5fa1d7debba8ad495fa841c50b9a5b6`. The public version reads BCPack tables at runtime. It also remaps local build paths. Its executable has a different hash from the historical private checkpoint.

On Windows x64, use Rust with the toolchain pinned in `engine/rust-toolchain.toml`, the Visual C++ x64 build tools and Windows SDK, and .NET Framework 4.x. From the root of the extracted source or clone, run in PowerShell:

```powershell
.\engine\scripts\build-nightshift-engine.ps1
.\Build.ps1 -Engine .\engine\target\nightshift\release\victory.exe -Test -Package
```

Open the ZIP from `build\`. The launcher recognizes your own build by the engine hash supplied to `-Engine`. To build just the launcher for the published engine, run `.\Build.ps1 -Test`. [Tagged source for 1.3.0 (ZIP)](https://github.com/xxghostkiller/mc-launcher/archive/refs/tags/v1.3.0.zip)

## License and credits

MC Nightshift and its Dense City engine modifications are released under **GPL-3.0-or-later**. You may study, modify, build and redistribute them under that license. VIctory, FoxHound and the other upstream contributors retain their copyright notices. Additional licenses are included with the engine and Windows download. Players obtain the game, AMD provider and format tables separately under their own terms. [License](https://github.com/xxghostkiller/mc-launcher/blob/v1.3.0/LICENSE.txt) · [Third-party notices](https://github.com/xxghostkiller/mc-launcher/blob/v1.3.0/engine/THIRD_PARTY_NOTICES.md)

Built with help from AI. The traffic jams were handcrafted by traffic.
