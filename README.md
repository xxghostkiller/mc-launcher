# MC Launcher

A Windows x64 launcher for compatible VIctoryUnified command-line builds. Choose **40%** (768 × 432) or **50%** (960 × 540) for 1920 × 1080 output with PC FidelityFX. Both settings turn off frame generation. The launcher remembers the last selection and closes after starting the emulator.

**[Download MC Launcher for Windows x64](https://github.com/xxghostkiller/mc-launcher/releases/latest/download/MC-Launcher-Windows-x64.zip)**

## First launch

1. Extract the ZIP and open **MC Launcher.exe** on Windows 11.
2. Select your own compatible VIctoryUnified emulator executable, the supported guest game executable from your authorized dump, and the `amd_fidelityfx_upscaler_dx12.dll` supplied by your trusted FidelityFX installation. The emulator must support `run <game.exe> --console series-s --execute` and the PC FidelityFX render-scale settings.
3. Choose a render scale and click **Play**. Start at 40% for a performance comparison. Change the scale the next time you launch.

In standalone mode, the emulator uses a dedicated data and shader-cache directory under `%LOCALAPPDATA%\MC Launcher\runtime`. Your selected paths and scale stay on your PC. Your existing emulator installation supplies its runtime dependencies. Existing saves can continue to be used through the original installation. This download contains the launcher and these instructions. Obtain the emulator, upscaler provider, and game separately.

MC Launcher is an independent launcher. Game compatibility and achieved frame rates depend on the emulator build, title and hardware.
