# MC Nightshift

A Windows launcher for city driving with VIctoryUnified. Pick **40%** for performance or **50%** for a sharper picture. Both request 1080p output with PC FidelityFX and frame generation off.

**[Download MC Nightshift for Windows 11 x64](https://github.com/xxghostkiller/mc-launcher/releases/latest/download/MC-Nightshift.exe)** · [ZIP and checksums](https://github.com/xxghostkiller/mc-launcher/releases/latest) · [Community driving results](https://github.com/xxghostkiller/mc-launcher/issues?q=is%3Aissue%20label%3Abenchmark)

![First-time setup showing the creator’s PC, folder selectors, picture quality and F8 recording](images/first-launch.png)

## First-time setup

1. Download **MC-Nightshift.exe** above and open it. If you use the ZIP, extract it first. Nightshift is a launcher. Have your own compatible VIctoryUnified emulator, authorized extracted game, and PC FidelityFX provider on this PC.
2. Click **Choose folder** next to **Emulator**, then choose the folder you extracted your emulator into. Nightshift also looks for the FidelityFX provider there. If several builds match, choose yours from the list.
3. Choose your **Game** folder. If **FidelityFX upscaler** still needs a file, choose the folder containing the provider from your emulator setup. **Pick file** lets you select a file directly when your installation uses a different layout.
4. Leave **40% · Performance** selected and click **Play**. Next time you can go straight to Play. **Change setup** lets you move to another installation.

| If setup asks for… | Look for… |
| --- | --- |
| Emulator | A compatible 64-bit VIctoryUnified command-line emulator, often named `victory.exe`. It must support the Series S run command, PC FidelityFX and render scale. |
| Game | The Xbox Series executable inside your extracted game. The supported city-driving setup uses `game_scarlett_master.exe`. |
| FidelityFX upscaler | The provider named `amd_fidelityfx_upscaler_dx12.dll`. Look in the emulator's runtime files or use the version specified by its maintainer. AMD documents its DirectX 12 providers in the [FSR SDK](https://gpuopen.com/amd-fsr-sdk/). |

Upgrading from MC Launcher 1.0? Your saved paths, scale, and configured Dense Trial profile carry over. Standalone data and shader caches stay in `%LOCALAPPDATA%\MC Launcher\runtime`.

## Record and share a drive

1. Select **Measure a 60-second drive with F8** before Play. Let the game warm up, then press **F8** with the game in focus as you enter a busy area. Keep driving for one minute.
2. In standalone mode, keep Nightshift open until it confirms completion. A compatible native-frame logger is required. With the Dense Trial profile, exit the game normally so its runner can finish the F8 report.
3. Click **Share my result**. Review your average native FPS, 1% low, long frames and render scale. You can add your PC specs and a short description of the scene. If your build lacks automatic recording, choose **Enter numbers** and use your own measured average.
4. Click **Open GitHub draft** to send the preview to GitHub. Sign in and click **Create** to publish under your account. You can also compare drives on the [community results board](https://github.com/xxghostkiller/mc-launcher/issues?q=is%3Aissue%20label%3Abenchmark).

Recording is optional and local. The app never posts automatically. The preview contains the fields you see. Saves, caches, paths and raw logs stay on your PC. For a useful comparison, describe where you drove and how long you let the game warm up.

## Creator’s test rig

Intel Core i7-13650HX · NVIDIA RTX 4070 Laptop GPU with 8 GB VRAM · 40 GB DDR5 RAM · Windows 11.

Built with help from AI. The traffic jams were handcrafted by traffic.
