# MC Nightshift

[**Download MC Nightshift for Windows 11 x64**](https://github.com/xxghostkiller/mc-launcher/releases/latest/download/MC-Nightshift.exe) · [Can my PC run it?](#can-my-pc-run-it) · [Community results](https://github.com/xxghostkiller/mc-launcher/issues?q=is%3Aissue%20label%3Abenchmark) · [ZIP and checksums](https://github.com/xxghostkiller/mc-launcher/releases/latest)

MC Nightshift opens your compatible Xbox Series game with PC FidelityFX at 40% or 50% render scale and frame generation off. Open **MC-Nightshift.exe** to start. Existing users can keep their saved setup.

## First-time setup

1. **Get the emulator.** Download the ZIP below. In **Downloads**, right-click **VIctoryUnified.5.0.2.zip** and select **Extract All → Extract**. In Nightshift, click **Choose folder** on the **Emulator** row. Pick the extracted folder containing **victory.exe**. Nightshift selects the engine for you. [Download VIctoryUnified 5.0.2 for Windows (10 MB)](https://github.com/Keel62155/VIctoryUnified/releases/download/5.0.2/VIctoryUnified.5.0.2.zip) · [Upstream release](https://github.com/Keel62155/VIctoryUnified/releases/tag/5.0.2)
2. **Choose your game.** On the **Game** row, select your own complete, authorized Xbox Series game folder on this PC. Keep **game_scarlett_master.exe**, **shaders.rpf**, and the rest of the game data together. The public emulator applies the scale settings to game build **1.0.2.1**. The publisher page lists the console editions. A store purchase alone does not give Nightshift an extracted folder on Windows. [Official game page](https://www.rockstargames.com/VI) · [Upstream version check](https://github.com/Keel62155/VIctoryUnified/blob/5.0.2/crates/victory-loader/src/hooks.rs#L166-L202)
3. **Get the upscaler.** Download the single AMD file below. On the **FidelityFX upscaler** row, click **Pick file**, open **Downloads**, and select **amd_fidelityfx_upscaler_dx12.dll**. Leave it where you selected it so Nightshift can find it next time. If the row already shows **Ready**, skip this download. [Download AMD’s DirectX 12 upscaler (55 MiB)](https://raw.githubusercontent.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/v2.4.0/Kits/FidelityFX/signedbin/amd_fidelityfx_upscaler_dx12.dll) · [Official AMD file page](https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/blob/v2.4.0/Kits/FidelityFX/signedbin/amd_fidelityfx_upscaler_dx12.dll)
4. **Press Play.** Leave **40% · Performance** selected for your first drive. Try **50% · Sharper picture** later. Both request 1080p output. The launcher remembers your files and scale.

![Nightshift first-time setup with links beside each required file](images/first-launch.png)

**If Play is grey:** the message at the top tells you which file is missing. If you see two emulator programs, pick **victory.exe**. **VIctoryUnified.exe** is the other launcher's window. If you moved a download, use **Change setup** to select its new location.

**If Windows says VCRUNTIME140, VCRUNTIME140_1 or MSVCP140 is missing:** the AMD upscaler uses Microsoft's Visual C++ runtime. Open the official x64 installer below, choose **Install** or **Repair**, then reopen Nightshift. [Download the Microsoft x64 runtime](https://aka.ms/vc14/vc_redist.x64.exe) · [Microsoft's download guide](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist)

## Can my PC run it?

| Part | What to look for |
| --- | --- |
| **System RAM** | **16 GB is the lowest tested** on earlier creator builds. They ran, but Windows had to page heavily to disk and city driving stuttered. **32 GB or more is recommended.** Below 16 GB is unverified. |
| **Graphics memory** | **8 GB or more of dedicated VRAM** is recommended. On a laptop, check the dedicated GPU. Shared GPU memory uses system RAM. |
| **GPU features** | Direct3D 12 with **Shader Model 6.6** and **mesh shaders**, exposed by your GPU driver. |
| **Rest of the PC** | Windows 11 x64, an Intel or AMD processor with **AVX2**, a compatible graphics driver, and an SSD. |

**Closest matches to development hardware:** the creator played on an **RTX 4070 Laptop 8 GB** with an **i7-13650HX and 40 GB RAM**. The public emulator’s developers used a **desktop RTX 4060 8 GB** and **32 GB RAM**. Dense-city FPS can vary even on the creator’s machine. [Upstream requirements and test rig](https://github.com/Keel62155/VIctoryUnified/blob/5.0.2/README.md#system-requirements)

**Other GPUs that may run it:** examples include a GeForce **RTX 2070**, desktop **RTX 3060 12 GB**, Radeon **RX 6800**, and Intel **Arc A770 16 GB**. Check the exact model’s VRAM and driver support. These examples have no Nightshift gameplay benchmark here. [NVIDIA specs](https://www.nvidia.com/en-us/geforce/graphics-cards/compare/) · [AMD GPU capabilities](https://gpuopen.com/rdna2/) · [Intel Arc graphics guide](https://www.intel.com/content/www/us/en/developer/articles/guide/arc-a-series-gaming-api-developer-optimization.html)

**Find your specs:** press **Ctrl + Shift + Esc → Performance**. Select **Memory** for system RAM. Select your dedicated **GPU** for the model and **Dedicated GPU memory** capacity. Nightshift’s **Can my PC run it?** button opens these instructions.

## Record and share a drive

**Using the linked VIctoryUnified 5.0.2?** That engine has no native F8 frame log. Use **Share my result → Enter numbers** if you have a measured native FPS. On compatible recording builds, follow these steps.

1. Select **Measure a 60-second drive with F8** before Play. Let the game warm up, then press **F8** with the game in focus as you enter a busy area. Keep driving for one minute.
2. In standalone mode, keep Nightshift open until it confirms completion. A compatible native-frame logger is required. With the Dense Trial profile, exit the game normally so its runner can finish the F8 report.
3. Click **Share my result**. Review your average native FPS, 1% low, long frames and render scale. You can add your PC specs and a short description of the scene. If your build lacks automatic recording, choose **Enter numbers** and use your own measured average.
4. Click **Open GitHub draft** to send the preview to GitHub. Sign in and click **Create** to publish under your account. You can also compare drives on the [community results board](https://github.com/xxghostkiller/mc-launcher/issues?q=is%3Aissue%20label%3Abenchmark).

Recording is optional and local. The app never posts automatically. The preview contains the fields you see. Saves, caches, paths and raw logs stay on your PC. For a useful comparison, describe where you drove and how long you let the game warm up.

## Creator’s test rig

Intel Core i7-13650HX · NVIDIA RTX 4070 Laptop GPU with 8 GB VRAM · 40 GB DDR5 RAM · Windows 11.

Built with help from AI. The traffic jams were handcrafted by traffic.

## License

MC Nightshift is a free-to-use, closed-source launcher. You can share the official download link and publish your own results. Each emulator and dependency linked above has its own license. [Launcher binary license](LICENSE.txt)

Copying or reconstructing parts of Nightshift’s implementation from the executable for use in another build requires written permission from xxghostkiller, subject to applicable law. This includes AI-assisted decompilation, translation, or rewriting of that code.
