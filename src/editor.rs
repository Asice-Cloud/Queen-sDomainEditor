use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};

use uesave::{MapEntry, Property, Save, SaveReader, StructType, Types, ValueVec};

const INVENTORY_PROPERTY: &str = "InventoryContents";
const EQUIPMENT_PROPERTY: &str = "Equipment";
const EQUIPMENT_SLOTS_PROPERTY: &str = "EquipmentSlots";
const WEAPON_LEVELS_PROPERTY: &str = "WeaponLevels";
const TELEPORTERS_PROPERTY: &str = "UnlockedTeleporters";
const NOTES_PROPERTY: &str = "CollectedNotes";
const SAVE_POINTS_PROPERTY: &str = "SavePointsVisited";
const ACCESSORY_SLOTS: [i32; 3] = [0, 1, 2];
const THROWING_WEAPON_SLOTS: [i32; 3] = [1000, 1001, 1002];
const WEAPON_SLOTS: [i32; 3] = [2000, 2001, 2002];
const ALL_EQUIPMENT_SLOTS: [i32; 9] = [
    ACCESSORY_SLOTS[0],
    ACCESSORY_SLOTS[1],
    ACCESSORY_SLOTS[2],
    THROWING_WEAPON_SLOTS[0],
    THROWING_WEAPON_SLOTS[1],
    THROWING_WEAPON_SLOTS[2],
    WEAPON_SLOTS[0],
    WEAPON_SLOTS[1],
    WEAPON_SLOTS[2],
];
pub const MAX_QUANTITY: i32 = 999_999;
pub const MAX_WEAPON_LEVEL: i32 = 99;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EquipmentCategory {
    Accessory,
    ThrowingWeapon,
    MainWeapon,
}

impl EquipmentCategory {
    pub fn label(self) -> &'static str {
        match self {
            Self::Accessory => "Accessories",
            Self::ThrowingWeapon => "Throwing Weapons",
            Self::MainWeapon => "Main Weapons",
        }
    }
}

#[derive(Debug)]
pub struct InventoryItem {
    pub path: String,
    pub quantity: i32,
    pub weapon_level: i32,
    pub edit_weapon_level: bool,
}

#[derive(Debug)]
pub struct EquipmentSlot {
    pub id: i32,
    pub item_path: Option<String>,
}

#[derive(Debug, Default)]
pub struct WorldProgress {
    pub unlocked_teleporters: Option<Vec<String>>,
    pub collected_notes: Option<Vec<String>>,
    pub save_points_visited: Option<Vec<String>>,
}

pub struct LoadedSave {
    pub source_path: PathBuf,
    original_bytes: Vec<u8>,
    pub items: Vec<InventoryItem>,
    pub equipment: Vec<EquipmentSlot>,
    pub world_progress: WorldProgress,
    pub player_level: Option<i32>,
}

impl LoadedSave {
    pub fn open(path: &Path) -> Result<Self, String> {
        let original_bytes = fs::read(path)
            .map_err(|error| format!("Unable to read save: {} ({error})", path.display()))?;
        let save = parse_save(&original_bytes)?;

        let mut round_trip = Vec::new();
        save.write(&mut round_trip)
            .map_err(|error| format!("Unable to validate save format: {error}"))?;
        if round_trip != original_bytes {
            return Err("This save cannot be round-tripped losslessly by the current parser; editing was stopped to protect the original.".into());
        }

        let inventory = read_string_int_map(&save, INVENTORY_PROPERTY)?;
        let weapon_levels = read_string_int_map(&save, WEAPON_LEVELS_PROPERTY)?;
        let mut items: Vec<_> = inventory
            .into_iter()
            .map(|(path, quantity)| {
                let weapon_level = weapon_levels.get(&path).copied();
                InventoryItem {
                    edit_weapon_level: weapon_level.is_some(),
                    weapon_level: weapon_level.unwrap_or(1),
                    path,
                    quantity,
                }
            })
            .collect();
        items.sort_by(|left, right| left.path.cmp(&right.path));

        let saved_slots = read_int_string_map(&save, EQUIPMENT_SLOTS_PROPERTY)?;
        let equipment = ALL_EQUIPMENT_SLOTS
            .into_iter()
            .map(|id| EquipmentSlot {
                id,
                item_path: saved_slots.get(&id).cloned(),
            })
            .collect();

        let world_progress = WorldProgress {
            unlocked_teleporters: read_optional_object_array(&save, TELEPORTERS_PROPERTY)?,
            collected_notes: read_optional_object_array(&save, NOTES_PROPERTY)?,
            save_points_visited: read_optional_object_array(&save, SAVE_POINTS_PROPERTY)?,
        };

        let player_level = match property(&save, "SavedPlayerLevel")? {
            Property::Int(level) => Some(*level),
            _ => None,
        };

        Ok(Self {
            source_path: path.to_path_buf(),
            original_bytes,
            items,
            equipment,
            world_progress,
            player_level,
        })
    }

    pub fn export(&self, output_path: &Path) -> Result<(), String> {
        if same_path(&self.source_path, output_path) {
            return Err("To protect the original save, export to a new file.".into());
        }
        if !output_path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("sav"))
        {
            return Err("The export file must use the .sav extension.".into());
        }
        if output_path.exists() {
            return Err(format!(
                "The output file already exists; choose a new filename to avoid overwriting a save: {}",
                output_path.display()
            ));
        }

        let mut edited_save = parse_save(&self.original_bytes)?;
        apply_edits(
            &mut edited_save,
            &self.items,
            &self.equipment,
            &self.world_progress,
        )?;

        let mut output_bytes = Vec::new();
        edited_save
            .write(&mut output_bytes)
            .map_err(|error| format!("Unable to generate save: {error}"))?;

        let verified_save = parse_save(&output_bytes)?;
        if verified_save != edited_save {
            return Err(
                "Export verification failed: the re-parsed data does not match the edited data."
                    .into(),
            );
        }

        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(output_path)
            .map_err(|error| {
                format!(
                    "Unable to create export file: {} ({error})",
                    output_path.display()
                )
            })?;
        if let Err(error) = file.write_all(&output_bytes).and_then(|_| file.sync_all()) {
            drop(file);
            if let Err(cleanup_error) = fs::remove_file(output_path) {
                return Err(format!(
                    "Failed to write export file: {error}; cleanup of the incomplete file also failed: {cleanup_error}"
                ));
            }
            return Err(format!("Failed to write export file: {error}"));
        }
        Ok(())
    }
}

fn parse_save(bytes: &[u8]) -> Result<Save, String> {
    let mut types = Types::new();
    types.add("DropCache.Key".to_owned(), StructType::Struct(None));
    types.add("DropCache.Value".to_owned(), StructType::Struct(None));
    SaveReader::new()
        .error_to_raw(true)
        .types(types)
        .read(bytes)
        .map_err(|error| format!("Unable to parse GVAS save: {error}"))
}

fn map_entries<'a>(save: &'a Save, property_name: &str) -> Result<&'a [MapEntry], String> {
    match property(save, property_name)? {
        Property::Map(entries) => Ok(entries),
        _ => Err(format!(
            "Save field {property_name} is not a recognized MapProperty; stopped to avoid corrupting the save."
        )),
    }
}

fn map_entries_mut<'a>(
    save: &'a mut Save,
    property_name: &str,
) -> Result<&'a mut Vec<MapEntry>, String> {
    match property_mut(save, property_name)? {
        Property::Map(entries) => Ok(entries),
        _ => Err(format!(
            "Save field {property_name} is not a recognized MapProperty and cannot be edited."
        )),
    }
}

fn property<'a>(save: &'a Save, property_name: &str) -> Result<&'a Property, String> {
    save.root
        .properties
        .0
        .iter()
        .find_map(|(key, value)| (key.1 == property_name).then_some(value))
        .ok_or_else(|| format!("Save is missing required field {property_name}."))
}

fn property_mut<'a>(save: &'a mut Save, property_name: &str) -> Result<&'a mut Property, String> {
    save.root
        .properties
        .0
        .iter_mut()
        .find_map(|(key, value)| (key.1 == property_name).then_some(value))
        .ok_or_else(|| format!("Save is missing required field {property_name}."))
}

fn read_string_int_map(save: &Save, property_name: &str) -> Result<HashMap<String, i32>, String> {
    let mut result = HashMap::new();
    for entry in map_entries(save, property_name)? {
        let key = match &entry.key {
            Property::Object(value) => value.clone(),
            _ => {
                return Err(format!(
                    "{property_name} contains a non-object path key and cannot be safely edited."
                ))
            }
        };
        let value = match &entry.value {
            Property::Int(value) => *value,
            _ => {
                return Err(format!(
                    "{property_name} contains a non-integer value and cannot be safely edited."
                ))
            }
        };
        if result.insert(key, value).is_some() {
            return Err(format!(
                "{property_name} contains a duplicate key and cannot be safely edited."
            ));
        }
    }
    Ok(result)
}

fn read_int_string_map(save: &Save, property_name: &str) -> Result<HashMap<i32, String>, String> {
    let mut result = HashMap::new();
    for entry in map_entries(save, property_name)? {
        let key = match &entry.key {
            Property::Int(value) => *value,
            _ => {
                return Err(format!(
                    "{property_name} contains a non-integer key and cannot be safely edited."
                ))
            }
        };
        let value = match &entry.value {
            Property::Object(value) => value.clone(),
            _ => {
                return Err(format!(
                    "{property_name} contains a non-object path value and cannot be safely edited."
                ))
            }
        };
        if result.insert(key, value).is_some() {
            return Err(format!(
                "{property_name} contains a duplicate key and cannot be safely edited."
            ));
        }
    }
    Ok(result)
}

fn read_optional_object_array(
    save: &Save,
    property_name: &str,
) -> Result<Option<Vec<String>>, String> {
    let Some(value) = save
        .root
        .properties
        .0
        .iter()
        .find_map(|(key, value)| (key.1 == property_name).then_some(value))
    else {
        return Ok(None);
    };
    match value {
        Property::Array(ValueVec::Object(values)) => Ok(Some(values.clone())),
        _ => Err(format!(
            "{property_name} is not an ObjectProperty array and cannot be safely edited."
        )),
    }
}

fn replace_optional_object_array(
    save: &mut Save,
    property_name: &str,
    values: Option<&[String]>,
) -> Result<(), String> {
    let Some(values) = values else {
        return Ok(());
    };
    match property_mut(save, property_name)? {
        Property::Array(ValueVec::Object(current)) => {
            *current = values.to_vec();
            Ok(())
        }
        _ => Err(format!(
            "{property_name} is not an ObjectProperty array and cannot be safely edited."
        )),
    }
}

fn set_string_int(entries: &mut Vec<MapEntry>, key: &str, value: i32) -> Result<(), String> {
    if let Some(entry) = entries
        .iter_mut()
        .find(|entry| matches!(&entry.key, Property::Object(existing) if existing == key))
    {
        match &mut entry.value {
            Property::Int(current) => {
                *current = value;
                Ok(())
            }
            _ => Err(
                "The target MapProperty value is not an integer and cannot be safely edited."
                    .into(),
            ),
        }
    } else {
        entries.push(MapEntry {
            key: Property::Object(key.to_owned()),
            value: Property::Int(value),
        });
        Ok(())
    }
}

fn set_int_string(
    entries: &mut Vec<MapEntry>,
    key: i32,
    value: Option<&str>,
) -> Result<(), String> {
    if let Some(value) = value {
        if let Some(entry) = entries
            .iter_mut()
            .find(|entry| matches!(&entry.key, Property::Int(existing) if *existing == key))
        {
            match &mut entry.value {
                Property::Object(current) => {
                    *current = value.to_owned();
                    return Ok(());
                }
                _ => return Err(
                    "The equipment slot value is not an object path and cannot be safely edited."
                        .into(),
                ),
            }
        } else {
            entries.push(MapEntry {
                key: Property::Int(key),
                value: Property::Object(value.to_owned()),
            });
        }
    } else {
        entries.retain(|entry| !matches!(&entry.key, Property::Int(existing) if *existing == key));
    }
    Ok(())
}

fn apply_edits(
    save: &mut Save,
    items: &[InventoryItem],
    equipment: &[EquipmentSlot],
    world_progress: &WorldProgress,
) -> Result<(), String> {
    let mut original_asset_paths: HashSet<String> = read_string_int_map(save, INVENTORY_PROPERTY)?
        .into_keys()
        .collect();
    original_asset_paths.extend(read_int_string_map(save, EQUIPMENT_SLOTS_PROPERTY)?.into_values());
    let original_weapon_levels = read_string_int_map(save, WEAPON_LEVELS_PROPERTY)?;

    let mut quantities = BTreeMap::new();
    for item in items {
        validate_asset_path_for_save(&item.path, &original_asset_paths)?;
        if !(0..=MAX_QUANTITY).contains(&item.quantity) {
            return Err(format!("Item quantity is out of range: {}", item.path));
        }
        if quantities
            .insert(item.path.clone(), item.quantity)
            .is_some()
        {
            return Err(format!(
                "The item list contains a duplicate path: {}",
                item.path
            ));
        }
        if item.edit_weapon_level {
            validate_weapon_level_for_save(&item.path, item.weapon_level, &original_weapon_levels)?;
        }
    }

    let mut selected_items = HashSet::new();
    for slot in equipment {
        if equipment_category(slot.id).is_none() {
            return Err(format!("Unsupported weapon slot: {}", slot.id));
        }
        if let Some(path) = &slot.item_path {
            validate_asset_path_for_save(path, &original_asset_paths)?;
            if !item_fits_slot(slot.id, path) {
                return Err(format!(
                    "{} cannot be equipped in {}: {path}",
                    item_label(path),
                    equipment_label(slot.id)
                ));
            }
            if !selected_items.insert(path.as_str()) {
                return Err(format!(
                    "The same item cannot be equipped in multiple slots: {path}"
                ));
            }
            if !quantities.contains_key(path) {
                return Err(format!(
                    "The equipped item is not in the inventory item list: {path}"
                ));
            }
            quantities
                .entry(path.clone())
                .and_modify(|quantity| *quantity = (*quantity).max(1));
        }
    }

    {
        let inventory = map_entries_mut(save, INVENTORY_PROPERTY)?;
        for (path, quantity) in &quantities {
            set_string_int(inventory, path, *quantity)?;
        }
    }
    {
        let weapon_levels = map_entries_mut(save, WEAPON_LEVELS_PROPERTY)?;
        for item in items.iter().filter(|item| item.edit_weapon_level) {
            set_string_int(weapon_levels, &item.path, item.weapon_level)?;
        }
    }
    {
        let equipment_slots = map_entries_mut(save, EQUIPMENT_SLOTS_PROPERTY)?;
        for slot in equipment {
            set_int_string(equipment_slots, slot.id, slot.item_path.as_deref())?;
        }
    }
    {
        let equipment_map = map_entries_mut(save, EQUIPMENT_PROPERTY)?;
        equipment_map.retain(
            |entry| {
                !matches!(&entry.value, Property::Int(slot) if ALL_EQUIPMENT_SLOTS.contains(&slot))
            },
        );
        for slot in equipment {
            if let Some(path) = &slot.item_path {
                equipment_map.push(MapEntry {
                    key: Property::Object(path.clone()),
                    value: Property::Int(slot.id),
                });
            }
        }
    }
    validate_world_progress(world_progress)?;
    replace_optional_object_array(
        save,
        TELEPORTERS_PROPERTY,
        world_progress.unlocked_teleporters.as_deref(),
    )?;
    replace_optional_object_array(
        save,
        NOTES_PROPERTY,
        world_progress.collected_notes.as_deref(),
    )?;
    replace_optional_object_array(
        save,
        SAVE_POINTS_PROPERTY,
        world_progress.save_points_visited.as_deref(),
    )?;
    Ok(())
}

fn validate_asset_path_for_save(
    path: &str,
    original_asset_paths: &HashSet<String>,
) -> Result<(), String> {
    if original_asset_paths.contains(path) {
        Ok(())
    } else {
        validate_asset_path(path)
    }
}

fn validate_weapon_level_for_save(
    path: &str,
    level: i32,
    original_weapon_levels: &HashMap<String, i32>,
) -> Result<(), String> {
    if original_weapon_levels.get(path) == Some(&level) {
        return Ok(());
    }
    if !is_main_weapon(path) || !(1..=MAX_WEAPON_LEVEL).contains(&level) {
        return Err(format!("Weapon level is out of range: {path}"));
    }
    Ok(())
}

fn validate_world_progress(progress: &WorldProgress) -> Result<(), String> {
    for (property_name, paths, prefix) in [
        (
            TELEPORTERS_PROPERTY,
            progress.unlocked_teleporters.as_deref(),
            "/Game/Blueprints/Areas/",
        ),
        (
            NOTES_PROPERTY,
            progress.collected_notes.as_deref(),
            "/Game/Notes/",
        ),
        (
            SAVE_POINTS_PROPERTY,
            progress.save_points_visited.as_deref(),
            "/Game/Blueprints/Areas/",
        ),
    ] {
        let Some(paths) = paths else {
            continue;
        };
        let mut unique = HashSet::new();
        for path in paths {
            if path == "None" {
                continue;
            }
            if path.len() > 512
                || !path.starts_with(prefix)
                || path.contains("..")
                || path.chars().any(char::is_control)
                || path.trim() != path
            {
                return Err(format!(
                    "{property_name} contains an invalid object path: {path}"
                ));
            }
            if !unique.insert(path) {
                return Err(format!(
                    "{property_name} contains a duplicate object path: {path}"
                ));
            }
        }
    }
    Ok(())
}

pub fn set_progress_value(paths: &mut Vec<String>, path: &str, enabled: bool) {
    if enabled {
        if !paths.iter().any(|existing| existing == path) {
            paths.push(path.to_owned());
        }
    } else {
        paths.retain(|existing| existing != path);
    }
}

pub fn is_weapon(path: &str) -> bool {
    path.starts_with("/Game/Items/Weapons/")
}

pub fn is_main_weapon(path: &str) -> bool {
    is_weapon(path) && !path.contains("/Daggers/")
}

pub fn equipment_category(slot: i32) -> Option<EquipmentCategory> {
    if ACCESSORY_SLOTS.contains(&slot) {
        Some(EquipmentCategory::Accessory)
    } else if THROWING_WEAPON_SLOTS.contains(&slot) {
        Some(EquipmentCategory::ThrowingWeapon)
    } else if WEAPON_SLOTS.contains(&slot) {
        Some(EquipmentCategory::MainWeapon)
    } else {
        None
    }
}

pub fn item_fits_slot(slot: i32, path: &str) -> bool {
    match equipment_category(slot) {
        Some(EquipmentCategory::Accessory) => path.starts_with("/Game/Items/Accessories/"),
        Some(EquipmentCategory::ThrowingWeapon) => is_weapon(path) && path.contains("/Daggers/"),
        Some(EquipmentCategory::MainWeapon) => is_main_weapon(path),
        None => false,
    }
}

pub fn validate_asset_path(path: &str) -> Result<(), String> {
    if path.len() > 256
        || !path.starts_with("/Game/Items/")
        || path.contains("..")
        || path.chars().any(char::is_control)
        || path.trim() != path
    {
        return Err(
            "Asset paths must start with /Game/Items/, be no longer than 256 characters, and contain no control characters or '..'.".into(),
        );
    }
    Ok(())
}

pub fn item_label(path: &str) -> &str {
    path.rsplit('/')
        .next()
        .unwrap_or(path)
        .split('.')
        .next()
        .unwrap_or(path)
}

fn same_path(left: &Path, right: &Path) -> bool {
    if left == right {
        return true;
    }
    match (fs::canonicalize(left), fs::canonicalize(right)) {
        (Ok(left), Ok(right)) => left == right,
        _ => false,
    }
}

pub fn equipment_label(slot: i32) -> &'static str {
    match slot {
        0 => "Accessory 1",
        1 => "Accessory 2",
        2 => "Accessory 3",
        1000 => "Throwing Weapon 1",
        1001 => "Throwing Weapon 2",
        1002 => "Throwing Weapon 3",
        2000 => "Main Weapon 1",
        2001 => "Main Weapon 2",
        2002 => "Main Weapon 3",
        _ => "Weapon Slot",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asset_paths_are_limited_to_game_items() {
        assert!(validate_asset_path("/Game/Items/Weapons/Test/Test.Test").is_ok());
        assert!(validate_asset_path("/Game/Engine/Bad.Bad").is_err());
        assert!(validate_asset_path("/Game/Items/../Engine/Bad").is_err());
    }

    #[test]
    fn existing_save_asset_paths_are_preserved_but_new_paths_are_validated() {
        let existing_path = "/Game/Blueprints/LegacyAsset.LegacyAsset".to_owned();
        let original_asset_paths = HashSet::from([existing_path.clone()]);

        assert!(validate_asset_path_for_save(&existing_path, &original_asset_paths).is_ok());
        assert!(validate_asset_path_for_save(
            "/Game/Blueprints/NewAsset.NewAsset",
            &original_asset_paths
        )
        .is_err());
        assert!(validate_asset_path_for_save(
            "/Game/Items/Weapons/Test/Test.Test",
            &original_asset_paths
        )
        .is_ok());
    }

    #[test]
    fn existing_weapon_levels_are_preserved_but_edits_are_validated() {
        let original_levels = HashMap::from([(
            "/Game/Items/Weapons/CookingPot/CookingPot_Item.CookingPot_Item".to_owned(),
            0,
        )]);
        let path = "/Game/Items/Weapons/CookingPot/CookingPot_Item.CookingPot_Item";

        assert!(validate_weapon_level_for_save(path, 0, &original_levels).is_ok());
        assert!(validate_weapon_level_for_save(path, 5, &original_levels).is_ok());
        assert!(validate_weapon_level_for_save(path, 100, &original_levels).is_err());
    }

    #[test]
    fn daggers_are_not_accepted_in_main_weapon_slots() {
        assert!(is_main_weapon(
            "/Game/Items/Weapons/FinalClaw/FinalClaw_Item.FinalClaw_Item"
        ));
        assert!(!is_main_weapon(
            "/Game/Items/Weapons/Daggers/Default/DefaultDagger.DefaultDagger"
        ));
    }

    #[test]
    fn equipment_slots_accept_only_their_item_category() {
        let accessory = "/Game/Items/Accessories/HealthCharm/HealthCharm.HealthCharm";
        let dagger = "/Game/Items/Weapons/Daggers/Fire/Fire.Fire";
        let sword = "/Game/Items/Weapons/Sword/Sword.Sword";

        assert!(item_fits_slot(0, accessory));
        assert!(!item_fits_slot(0, dagger));
        assert!(item_fits_slot(1000, dagger));
        assert!(!item_fits_slot(1000, sword));
        assert!(item_fits_slot(2000, sword));
        assert!(!item_fits_slot(2000, accessory));
        assert!(!item_fits_slot(9999, sword));
    }

    #[test]
    fn string_integer_maps_update_without_duplicate_keys() {
        let mut entries = vec![MapEntry {
            key: Property::Object("/Game/Items/Weapons/Test.Test".into()),
            value: Property::Int(0),
        }];
        set_string_int(&mut entries, "/Game/Items/Weapons/Test.Test", 1).unwrap();
        set_string_int(&mut entries, "/Game/Items/Weapons/New.New", 2).unwrap();
        assert_eq!(entries.len(), 2);
        assert!(matches!(entries[0].value, Property::Int(1)));
        assert!(matches!(entries[1].value, Property::Int(2)));
    }

    #[test]
    fn progress_selection_is_idempotent_and_preserves_other_entries() {
        let mut paths = vec![
            "None".to_owned(),
            "/Game/Notes/Intro_Guide.Intro_Guide".into(),
        ];
        set_progress_value(&mut paths, "/Game/Notes/Intro_Guide.Intro_Guide", true);
        assert_eq!(paths.len(), 2);

        set_progress_value(&mut paths, "/Game/Notes/Intro_Guide.Intro_Guide", false);
        assert_eq!(paths, ["None"]);
    }

    #[test]
    fn world_progress_rejects_paths_outside_expected_game_content() {
        let valid = WorldProgress {
            unlocked_teleporters: Some(vec![
                "/Game/Blueprints/Areas/1GreenRuins/Ruins_Teleporter.Ruins_Teleporter".into(),
            ]),
            collected_notes: Some(vec!["None".into()]),
            save_points_visited: Some(vec![]),
        };
        assert!(validate_world_progress(&valid).is_ok());

        let invalid = WorldProgress {
            unlocked_teleporters: Some(vec!["/Game/Items/Bad.Bad".into()]),
            ..WorldProgress::default()
        };
        assert!(validate_world_progress(&invalid).is_err());
    }

    #[test]
    fn missing_world_progress_fields_are_valid_and_preserved() {
        assert!(validate_world_progress(&WorldProgress::default()).is_ok());
    }

    #[test]
    #[ignore = "Requires a local Queen's Domain save; set QD_GAME_SAVE to run"]
    fn edits_world_progress_in_real_save_and_reparses() {
        let path = std::env::var_os("QD_GAME_SAVE").expect("set QD_GAME_SAVE to a World*.sav");
        let mut loaded = LoadedSave::open(Path::new(&path)).unwrap();
        let teleporter = "/Game/Blueprints/Areas/1GreenRuins/Ruins_Teleporter.Ruins_Teleporter";
        let note = "/Game/Notes/Tutorials/Intro_Guide.Intro_Guide";
        let save_point = "/Game/Blueprints/Areas/1GreenRuins/GR_Camp_Save.GR_Camp_Save";
        set_progress_value(
            loaded
                .world_progress
                .unlocked_teleporters
                .as_mut()
                .expect("World0 should include unlocked teleporters"),
            teleporter,
            true,
        );
        set_progress_value(
            loaded
                .world_progress
                .collected_notes
                .as_mut()
                .expect("World0 should include collected notes"),
            note,
            true,
        );
        set_progress_value(
            loaded
                .world_progress
                .save_points_visited
                .as_mut()
                .expect("World0 should include visited save points"),
            save_point,
            true,
        );

        let mut edited_save = parse_save(&loaded.original_bytes).unwrap();
        apply_edits(
            &mut edited_save,
            &loaded.items,
            &loaded.equipment,
            &loaded.world_progress,
        )
        .unwrap();
        let mut bytes = Vec::new();
        edited_save.write(&mut bytes).unwrap();
        let reparsed_save = parse_save(&bytes).unwrap();
        assert_eq!(reparsed_save, edited_save);
        assert!(
            read_optional_object_array(&reparsed_save, TELEPORTERS_PROPERTY)
                .unwrap()
                .unwrap()
                .contains(&teleporter.to_owned())
        );
        assert!(read_optional_object_array(&reparsed_save, NOTES_PROPERTY)
            .unwrap()
            .unwrap()
            .contains(&note.to_owned()));
        assert!(
            read_optional_object_array(&reparsed_save, SAVE_POINTS_PROPERTY)
                .unwrap()
                .unwrap()
                .contains(&save_point.to_owned())
        );

        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let output_path = std::env::temp_dir().join(format!(
            "qd-save-editor-test-{}-{nonce}.sav",
            std::process::id()
        ));
        loaded.export(&output_path).unwrap();
        let exported = LoadedSave::open(&output_path).unwrap();
        assert!(exported
            .world_progress
            .unlocked_teleporters
            .unwrap()
            .contains(&teleporter.to_owned()));
        std::fs::remove_file(output_path).unwrap();
    }

    #[test]
    #[ignore = "Requires a local save without world-progress fields; set QD_GAME_SAVE to run"]
    fn opens_and_exports_save_with_missing_world_progress_fields() {
        let path = std::env::var_os("QD_GAME_SAVE").expect("set QD_GAME_SAVE to a World*.sav");
        let loaded = LoadedSave::open(Path::new(&path)).unwrap();
        assert!(
            loaded.world_progress.unlocked_teleporters.is_none(),
            "The test save should not contain UnlockedTeleporters"
        );

        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let output_path = std::env::temp_dir().join(format!(
            "qd-save-editor-test-{}-{nonce}.sav",
            std::process::id()
        ));
        loaded.export(&output_path).unwrap();
        let exported = LoadedSave::open(&output_path).unwrap();
        assert!(exported.world_progress.unlocked_teleporters.is_none());
        std::fs::remove_file(output_path).unwrap();
    }

    #[test]
    fn equipment_slots_can_be_added_updated_and_removed() {
        let mut entries = vec![MapEntry {
            key: Property::Int(2000),
            value: Property::Object("/Game/Items/Weapons/Old.Old".into()),
        }];
        set_int_string(&mut entries, 2000, Some("/Game/Items/Weapons/New.New")).unwrap();
        assert!(matches!(&entries[0].value, Property::Object(path) if path.ends_with("New.New")));
        set_int_string(&mut entries, 2000, None).unwrap();
        assert!(entries.is_empty());
    }
}
