# Queen's Domain Save Editor

[简体中文](README.zh-CN.md)

A local desktop save editor for Windows and Linux. Save files are processed on your computer and are never uploaded.

## Features

- Open `World*.sav` files and verify GVAS format and lossless round-trip compatibility.
- View and edit inventory item quantities, including changing an existing zero-quantity entry to owned.
- Load item names from the game's `.pak` file to search for and add items by name.
- Optionally enter a `/Game/Items/...` asset path manually using the advanced option.
- Edit levels of existing weapons.
- Configure three accessory slots, three throwing weapon slots, and three main weapon slots. Equipped items are automatically added to the inventory.
- Edit unlocked teleporters, collected notes, and visited save points. Entries can be added from the local game PAK.
- Preserve unrecognized world-progress paths and the `"None"` placeholder in the notes array.
- Some save slots may not contain all world-progress fields. Missing fields are preserved and shown as unavailable instead of preventing the save from opening.
- Export to a new file and verify it by parsing it again. The source save and any existing output file are never overwritten.

The editor currently supports inventory, weapon levels, nine equipment slots, and the three world-progress categories above. Other save fields, `Challenges`, and achievements are not supported.

## Usage

1. Close the game so it cannot overwrite the save while you are editing.
2. Launch the editor and open `World0.sav` or another `World*.sav` file.
3. Click **Load Game Data...** and select `QueensDomain/Content/Paks/QueensDomain-WindowsNoEditor.pak` from the game installation directory. This loads searchable item names and world-progress entries.
4. Edit item quantities, weapon levels, equipment slots, or check entries to unlock, collect, or visit on the **World Progress** tab.
5. Click **Save As...**, choose any folder, and export a new `.sav` file.
6. Back up your save directory before replacing the corresponding `World*.sav` with the exported file. Keep the original and a backup when testing for the first time.
7. If Steam Cloud reports a conflict, choose to keep the newly exported local save.

Common save locations:

- Windows: `%LOCALAPPDATA%\QueensDomain\Saved\SaveGames\<SteamID>\`
- Steam/Proton: `~/.local/share/Steam/steamapps/compatdata/1799840/pfx/drive_c/users/steamuser/AppData/Local/QueensDomain/Saved/SaveGames/<SteamID>/`

Steam library locations may differ; use the path for your installation.

## Build

Rust stable and a working desktop graphics environment are required:

```sh
cd QD
cargo run --release
```

The first build downloads Rust dependencies from crates.io. Linux desktops may also need system X11/Wayland graphics libraries.

## Save Safety and Compatibility

The editor uses `uesave` to read and write UE4 GVAS saves. It stops with an error if a save cannot be round-tripped losslessly, required fields have an unexpected format, or export verification fails. It never modifies the source save. The Save As dialog can export to any folder; the editor only creates a new `.sav` file and refuses to overwrite an existing destination.

Items are identified by their in-game asset paths. When searching by name, the editor reads item data and name strings from the local game `.pak` and maps the selected name to the exact asset path used by the save; it does not guess paths from wiki names. Asset paths can also be entered manually using the advanced option.

## Credits and Licenses

Save-field and asset-path research was informed by [`qd-save-report`](https://github.com/Skryvvara/qd-tools) from [Skryvvara/qd-tools](https://github.com/Skryvvara/qd-tools) (MIT). GVAS reading and writing are provided by [trumank/uesave](https://github.com/trumank/uesave) (MIT). Third-party code was not copied into this tool. Dependency versions and licenses are documented in `Cargo.lock`.
