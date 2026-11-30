mod cursor;
mod pak;
mod uasset;
mod value;

use std::{collections::HashMap, path::Path};

#[derive(Clone, Debug)]
pub struct GameItem {
    pub path: String,
    pub name: String,
}

#[derive(Clone, Debug)]
pub struct WorldProgressItem {
    pub path: String,
    pub name: String,
}

#[derive(Default)]
pub struct WorldProgressCatalog {
    pub teleporters: Vec<WorldProgressItem>,
    pub notes: Vec<WorldProgressItem>,
    pub save_points: Vec<WorldProgressItem>,
}

pub struct CatalogData {
    pub items: Vec<GameItem>,
    pub unnamed_items: usize,
    pub world_progress: WorldProgressCatalog,
}

pub fn load_item_catalog(path: &Path) -> Result<CatalogData, String> {
    let pak = pak::Pak::open(path)?;
    let strings = load_strings(&pak)?;
    let prefix = format!("{}/Content/", pak.project);
    let mut assets: Vec<&String> = pak
        .entries
        .keys()
        .filter(|key| {
            key.starts_with(&prefix) && key.ends_with(".uasset") && key.contains("/Items/")
        })
        .collect();
    assets.sort();

    let mut items = HashMap::new();
    let mut unnamed_items = 0;
    for asset_path in assets {
        let header = pak
            .read(asset_path)
            .map_err(|error| format!("Unable to read game item asset {asset_path}: {error}"))?;
        if !contains(&header, b"FS_ItemData_C") {
            continue;
        }
        let Some(game_path) = pak.game_path(asset_path) else {
            continue;
        };
        let asset = pak
            .asset(&game_path)
            .map_err(|error| format!("Unable to parse game item asset {game_path}: {error}"))?;
        for export in &asset.exports {
            if asset.class_of(export).0 != "FS_ItemData_C" {
                continue;
            }
            let properties = asset
                .export_props(export)
                .map_err(|error| format!("Unable to read item data in {game_path}: {error}"))?;
            let raw_name = properties
                .get("Name")
                .and_then(value::Value::as_str)
                .unwrap_or_default();
            let name = match raw_name.strip_prefix('@') {
                Some(key) => strings.get(key).cloned().unwrap_or_else(|| key.to_owned()),
                None => raw_name.to_owned(),
            };
            if name.trim().is_empty() {
                unnamed_items += 1;
                continue;
            }
            let item_path = format!("{game_path}.{}", export.name);
            items.insert(
                item_path.clone(),
                GameItem {
                    path: item_path,
                    name: name.trim().to_owned(),
                },
            );
        }
    }

    if items.is_empty() {
        return Err(
            "No Queen's Domain item data was found in this PAK. Select the game's main .pak file."
                .into(),
        );
    }

    let mut items: Vec<_> = items.into_values().collect();
    items.sort_by(|left, right| {
        left.name
            .to_lowercase()
            .cmp(&right.name.to_lowercase())
            .then_with(|| left.path.cmp(&right.path))
    });
    Ok(CatalogData {
        items,
        unnamed_items,
        world_progress: load_world_progress_catalog(&pak),
    })
}

fn load_world_progress_catalog(pak: &pak::Pak) -> WorldProgressCatalog {
    let prefix = format!("{}/Content/", pak.project);
    let mut catalog = WorldProgressCatalog::default();
    for asset_path in pak.entries.keys().filter(|key| {
        key.starts_with(&prefix)
            && key.ends_with(".uasset")
            && (key.contains("/Blueprints/Areas/") || key.contains("/Notes/"))
    }) {
        let Some(game_path) = pak.game_path(asset_path) else {
            continue;
        };
        let Some(name) = game_path.rsplit('/').next() else {
            continue;
        };
        let name_lower = name.to_lowercase();
        let item = WorldProgressItem {
            path: format!("{game_path}.{name}"),
            name: name.replace('_', " "),
        };

        if game_path.starts_with("/Game/Notes/") {
            catalog.notes.push(item);
        } else if name_lower == "teleporter" || name_lower.ends_with("_teleporter") {
            catalog.teleporters.push(item);
        } else if name_lower.ends_with("_save") {
            catalog.save_points.push(item);
        }
    }

    for items in [
        &mut catalog.teleporters,
        &mut catalog.notes,
        &mut catalog.save_points,
    ] {
        items.sort_by(|left, right| {
            left.name
                .to_lowercase()
                .cmp(&right.name.to_lowercase())
                .then_with(|| left.path.cmp(&right.path))
        });
        items.dedup_by(|left, right| left.path == right.path);
    }
    catalog
}

fn load_strings(pak: &pak::Pak) -> Result<HashMap<String, String>, String> {
    let asset = pak.asset("/Game/StringTables/ImportedStringTable")?;
    let export = asset
        .exports
        .first()
        .ok_or("The game string table has no exports")?;
    let mut parser = asset.parser_at(export.off);
    parser.props(Some(export.off + export.size))?;
    parser.cursor.i32()?;
    parser.cursor.fstring()?;
    let count = parser.cursor.i32()?;
    if !(0..=100_000).contains(&count) {
        return Err("The game string table has an invalid entry count".into());
    }
    let mut strings = HashMap::new();
    for _ in 0..count {
        let key = parser.cursor.fstring()?;
        let value = parser.cursor.fstring()?;
        strings.insert(key, value);
    }
    Ok(strings)
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "Requires a local Queen's Domain PAK file; set QD_GAME_PAK to run"]
    fn reads_item_names_from_game_pak() {
        let path =
            std::env::var_os("QD_GAME_PAK").expect("set QD_GAME_PAK to the game's .pak file");
        let catalog = load_item_catalog(Path::new(&path)).unwrap();
        assert!(!catalog.items.is_empty());
        assert!(catalog
            .items
            .iter()
            .any(|item| item.path.ends_with("/FinalSword_Item.FinalSword_Item")));
        assert!(catalog.items.iter().all(|item| !item.name.is_empty()));
        assert!(catalog
            .world_progress
            .teleporters
            .iter()
            .any(|item| { item.path.ends_with("/Ruins_Teleporter.Ruins_Teleporter") }));
        assert!(catalog
            .world_progress
            .notes
            .iter()
            .any(|item| { item.path.ends_with("/Intro_Guide.Intro_Guide") }));
        assert!(catalog
            .world_progress
            .save_points
            .iter()
            .any(|item| item.path.ends_with("/GR_Camp_Save.GR_Camp_Save")));
        println!(
            "Loaded {} game items; skipped {} unnamed entries; world data: {} teleporters, {} notes, {} save points",
            catalog.items.len(),
            catalog.unnamed_items,
            catalog.world_progress.teleporters.len(),
            catalog.world_progress.notes.len(),
            catalog.world_progress.save_points.len()
        );
        for item in catalog
            .items
            .iter()
            .filter(|item| item.path.ends_with("/FinalSword_Item.FinalSword_Item"))
        {
            println!("{} => {}", item.name, item.path);
        }
    }
}
