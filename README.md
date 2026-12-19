# Pangxie Loader

A crabby modloader for Spelunky 2 on the Switch.

Only supports Switch version 1.28 (update v524288). Other versions need a different offset in `src/lib.rs`:

| Game version | `read_encrypted_file` offset |
|---|---|
| 1.22.2a [v0] | 0x332100 |
| 1.23 [v196608] | 0x31f7a0 |
| 1.25 [v262144] | 0x31db90 |
| 1.25.2c [v327680] | 0x31f5e0 |
| 1.28 [v524288] | 0x323590 |

Offsets from CaseyBakey in jam1garner/pangxie-loader#1.

Latest downloads can be found in [Releases](https://github.com/jam1garner/pangxie-loader/releases).

## Build From Source

#### Build Dependencies

* Rust
* cargo-skyline
* DevkitPro aarch64 toolchain (with `aarch64-none-elf-gcc` in path)
* git

#### Runtime Dependencies

* [Skyline](https://github.com/skyline-dev/skyline)
* [Atmosphère](https://github.com/Atmosphere-NX/Atmosphere)

#### Build

```
cargo skyline build --release
```

(resulting skyline plugin will be in `target/aarch64-skyline-switch/release/libpangxie_loader.nro`)

## Install

1. Copy skyline's `subsdk9` to `sd:/atmosphere/contents/01007EC013ABC000/exefs`, along with a `main.npdm` built for
   Spelunky 2 (see below). Do **not** use the `main.npdm` that ships with Skyline: it is made for Smash Ultimate and
   drops Spelunky's own memory flags.
2. Copy `libpangxie_loader.nro` to `sd:/atmosphere/contents/01007EC013ABC000/romfs/skyline/plugins`

(Alternatively use `cargo skyline install` to install from source)

#### Building `main.npdm`

Dump the game's ExeFS (e.g. with nxdumptool) and run:

```
python3 tools/patch_npdm.py <dumped main.npdm> <skyline cross.npdm> main.npdm
```

This keeps the game's own settings, adds the syscalls Skyline needs and grants SD card access.

#### Run With Logging

```
cargo skyline run
```

## Add Mods

Mods go into `sd:/spelunky2/mods`, with each subfolder representing a modpack, similar to modlunky.

For example:

```
spelunky2 
  L mods 
    L remix_mod 
      L Data 
        L Levels
        L Textures
```
