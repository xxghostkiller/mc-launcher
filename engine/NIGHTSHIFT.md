# Build the MC Nightshift Dense engine

The MC Nightshift engine is a GPL-3.0-or-later fork of FoxHound. Its base is [FoxHound revision 2602512](https://github.com/readmet3xt-lab/foxhound/commit/2602512ada19aed78b202820ac0a9179eeefcfef). The Meshlet wave32 translator has its own [origin record](crates/victory-meshlet-wave32/ORIGIN.md).

## Build on Windows

Use Windows x64, Microsoft C++ build tools with the x64 MSVC linker and Windows SDK, and rustup with the version in `rust-toolchain.toml`. Open PowerShell in this directory and run:

```powershell
.\scripts\build-nightshift-engine.ps1
```

The executable is written to `target\nightshift\release\victory.exe`. Cargo uses the included lockfile. For development, `cargo test --locked --release -p victory-formats --lib bcpack::tests` runs texture-format checks. Optional tests accept separately supplied local inputs.

## BCPack texture tables

This workload needs an authorized local copy of `bcpack-tables.bin`. Set `VICTORY_BCPACK_TABLES` to its full path or put it in the engine's configured data directory. The file is 77,982 bytes and has SHA-256 `1f1d4760419202bb5672f0c428ce51e456b5d08fbaec8f371d043fd94e01c36b`. The engine verifies the file and parses the tables once. It uses the same parameters and decoder as the private checkpoint. Use your own compatible game installation and FidelityFX provider at runtime.

## Changes in the public engine

On December 2, 2026, the Dense Trial changes were prepared for public distribution. They are based on private revision `b1d1a9f8e5fa1d7debba8ad495fa841c50b9a5b6` (tree `f788603e2a4a57866ae19104bf07409f31b405ff`). The public build loads external BCPack tables, removes the build-machine directory from the runtime repository guard and remaps compiler paths. These changes give its executable a different checksum from the original private build.

The engine includes prior-key background graphics pipeline preparation, upload and descriptor preparation changes, and the optional conditional heap classifier. Resource-dependent operations retain their fallback. Pipeline history is learned from each player's sessions.

## License and credits

The engine is licensed under [GPL-3.0-or-later](LICENSE). See [third-party notices](THIRD_PARTY_NOTICES.md) and [dependency notices](license-notices/RUST-DEPENDENCY-NOTICES.txt) for credits, additional terms and package sources. External upscalers, format tables, save data, cache contents and the game are supplied separately.
