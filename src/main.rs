mod editor;
mod game_assets;

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::Duration,
};

use editor::{
    equipment_category, equipment_label, is_main_weapon, item_fits_slot, item_label,
    validate_asset_path, EquipmentCategory, LoadedSave,
};
use eframe::egui;
use game_assets::{
    load_item_catalog, CatalogData, GameItem, WorldProgressCatalog, WorldProgressItem,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Inventory,
    Equipment,
    WorldProgress,
}

#[derive(Clone, Copy)]
enum SaveDialogAction {
    OpenSave,
    ExportSave,
}

struct QdSaveEditor {
    loaded: Option<LoadedSave>,
    tab: Tab,
    search: String,
    add_path: String,
    catalog: ItemCatalog,
    save_dialog_receiver: Option<Receiver<(SaveDialogAction, Option<PathBuf>)>>,
    status: Option<(bool, String)>,
}

#[derive(Default)]
struct ItemCatalog {
    items: Vec<GameItem>,
    world_progress: WorldProgressCatalog,
    names_by_path: HashMap<String, String>,
    search: String,
    selected_path: Option<String>,
    receiver: Option<Receiver<Result<Option<CatalogData>, String>>>,
    loading: bool,
}

impl ItemCatalog {
    fn load(&mut self, status: &mut Option<(bool, String)>) {
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.loading = true;
        *status = Some((true, "Waiting for game PAK selection...".into()));
        thread::spawn(move || {
            let Some(path) = rfd::FileDialog::new()
                .set_title("Select Queen's Domain game PAK")
                .add_filter("Queen's Domain game archive", &["pak"])
                .pick_file()
            else {
                let _ = sender.send(Ok(None));
                return;
            };
            let result = load_item_catalog(&path).map(Some);
            let _ = sender.send(result);
        });
    }

    fn poll(&mut self, status: &mut Option<(bool, String)>) {
        let received = match self.receiver.as_ref().map(Receiver::try_recv) {
            Some(Ok(result)) => Some(result),
            Some(Err(TryRecvError::Disconnected)) => Some(Err(
                "The item catalog loader stopped unexpectedly.".to_owned(),
            )),
            Some(Err(TryRecvError::Empty)) | None => None,
        };
        let Some(result) = received else {
            return;
        };
        self.receiver = None;
        self.loading = false;
        match result {
            Ok(Some(catalog)) => {
                let count = catalog.items.len();
                let skipped = catalog.unnamed_items;
                let teleporter_count = catalog.world_progress.teleporters.len();
                let note_count = catalog.world_progress.notes.len();
                let save_point_count = catalog.world_progress.save_points.len();
                self.names_by_path = catalog
                    .items
                    .iter()
                    .map(|item| (item.path.clone(), item.name.clone()))
                    .collect();
                self.items = catalog.items;
                self.world_progress = catalog.world_progress;
                self.search.clear();
                self.selected_path = None;
                *status = Some((
                    true,
                    format!(
                        "Loaded {count} item names and world progress data ({teleporter_count} teleporters, {note_count} notes, {save_point_count} save points){}.",
                        if skipped == 0 {
                            String::new()
                        } else {
                            format!("; skipped {skipped} unnamed items")
                        }
                    ),
                ));
            }
            Ok(None) => *status = None,
            Err(error) => *status = Some((false, error)),
        }
    }

    fn display_name<'a>(&'a self, path: &'a str) -> &'a str {
        self.names_by_path
            .get(path)
            .filter(|name| !name.is_empty())
            .map(String::as_str)
            .unwrap_or_else(|| item_label(path))
    }
}

impl Default for QdSaveEditor {
    fn default() -> Self {
        Self {
            loaded: None,
            tab: Tab::Inventory,
            search: String::new(),
            add_path: String::new(),
            catalog: ItemCatalog::default(),
            save_dialog_receiver: None,
            status: None,
        }
    }
}

impl QdSaveEditor {
    fn open_save(&mut self) {
        let (sender, receiver) = mpsc::channel();
        self.save_dialog_receiver = Some(receiver);
        self.status = Some((true, "Waiting for save file selection...".into()));
        thread::spawn(move || {
            let path = rfd::FileDialog::new()
                .set_title("Open Queen's Domain save")
                .add_filter("Queen's Domain save", &["sav"])
                .pick_file();
            let _ = sender.send((SaveDialogAction::OpenSave, path));
        });
    }

    fn export_save(&mut self) {
        let Some(loaded) = &self.loaded else {
            return;
        };
        let dialog = rfd::FileDialog::new()
            .set_title("Export edited Queen's Domain save")
            .add_filter("Queen's Domain save", &["sav"])
            .set_file_name(default_output_name(&loaded.source_path));
        let (sender, receiver) = mpsc::channel();
        self.save_dialog_receiver = Some(receiver);
        self.status = Some((true, "Waiting for export location...".into()));
        thread::spawn(move || {
            let path = dialog.save_file();
            let _ = sender.send((SaveDialogAction::ExportSave, path));
        });
    }

    fn poll_save_dialog(&mut self) {
        let received = match self.save_dialog_receiver.as_ref().map(Receiver::try_recv) {
            Some(Ok(result)) => Some(result),
            Some(Err(TryRecvError::Disconnected)) => {
                self.save_dialog_receiver = None;
                self.status = Some((
                    false,
                    "The file dialog stopped unexpectedly. Please try again.".into(),
                ));
                return;
            }
            Some(Err(TryRecvError::Empty)) | None => None,
        };
        let Some((action, path)) = received else {
            return;
        };
        self.save_dialog_receiver = None;
        let Some(path) = path else {
            self.status = None;
            return;
        };
        match action {
            SaveDialogAction::OpenSave => match LoadedSave::open(&path) {
                Ok(save) => {
                    self.status = Some((
                        true,
                        format!(
                            "Loaded {} with {} inventory entries. The original file is unchanged.",
                            path.display(),
                            save.items.len()
                        ),
                    ));
                    self.loaded = Some(save);
                }
                Err(error) => self.status = Some((false, error)),
            },
            SaveDialogAction::ExportSave => {
                let Some(loaded) = &self.loaded else {
                    self.status = Some((false, "No save is loaded to export.".into()));
                    return;
                };
                match loaded.export(&path) {
                    Ok(()) => {
                        self.status = Some((
                            true,
                            format!("Exported and verified successfully: {}", path.display()),
                        ));
                    }
                    Err(error) => self.status = Some((false, error)),
                }
            }
        }
    }

    fn add_item(
        loaded: &mut LoadedSave,
        add_path: &mut String,
        status: &mut Option<(bool, String)>,
    ) {
        let path = add_path.trim();
        if let Err(error) = validate_asset_path(path) {
            *status = Some((false, error));
            return;
        }
        if loaded.items.iter().any(|item| item.path == path) {
            *status = Some((false, "This item is already in the inventory.".into()));
            return;
        }
        loaded.items.push(editor::InventoryItem {
            path: path.to_owned(),
            quantity: 1,
            weapon_level: 1,
            edit_weapon_level: false,
        });
        loaded
            .items
            .sort_by(|left, right| left.path.cmp(&right.path));
        add_path.clear();
        *status = Some((
            true,
            "Item added to the inventory list; it will be written only when you export.".into(),
        ));
    }
}

impl eframe::App for QdSaveEditor {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.catalog.poll(&mut self.status);
        self.poll_save_dialog();
        if self.catalog.loading || self.save_dialog_receiver.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        egui::TopBottomPanel::top("header").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Queen's Domain Save Editor");
                ui.separator();
                let dialog_available = !self.catalog.loading && self.save_dialog_receiver.is_none();
                if ui
                    .add_enabled(dialog_available, egui::Button::new("Load Game Data..."))
                    .clicked()
                {
                    self.catalog.load(&mut self.status);
                }
                if ui
                    .add_enabled(dialog_available, egui::Button::new("Open .sav..."))
                    .clicked()
                {
                    self.open_save();
                }
                if self.loaded.is_some()
                    && ui
                        .add_enabled(dialog_available, egui::Button::new("Save As..."))
                        .clicked()
                {
                    self.export_save();
                }
            });
        });

        egui::TopBottomPanel::bottom("footer").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("Processed locally · Original save is never overwritten · Export is re-parsed and verified");
                if let Some((success, message)) = &self.status {
                    ui.separator();
                    ui.colored_label(
                        if *success {
                            egui::Color32::LIGHT_GREEN
                        } else {
                            egui::Color32::LIGHT_RED
                        },
                        message,
                    );
                }
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            let Some(loaded) = &mut self.loaded else {
                ui.vertical_centered(|ui| {
                    ui.add_space(72.0);
                    ui.heading("Select a World*.sav save file to begin");
                    ui.add_space(10.0);
                    ui.label("Supports inventory, equipment slots, and world progress.");
                    ui.label("Saves are never uploaded; all changes are exported to a new file.");
                    ui.add_space(20.0);
                    if ui
                        .add_enabled(
                            !self.catalog.loading && self.save_dialog_receiver.is_none(),
                            egui::Button::new("Open Save..."),
                        )
                        .clicked()
                    {
                        self.open_save();
                    }
                });
                return;
            };

            ui.horizontal_wrapped(|ui| {
                ui.label(format!("Source file: {}", loaded.source_path.display()));
                if let Some(level) = loaded.player_level {
                    ui.separator();
                    ui.label(format!("Player level: {level}"));
                }
            });
            ui.separator();

            ui.horizontal(|ui| {
                if ui
                    .selectable_label(self.tab == Tab::Inventory, "Inventory")
                    .clicked()
                {
                    self.tab = Tab::Inventory;
                }
                if ui
                    .selectable_label(self.tab == Tab::Equipment, "Weapon Slots")
                    .clicked()
                {
                    self.tab = Tab::Equipment;
                }
                if ui
                    .selectable_label(self.tab == Tab::WorldProgress, "World Progress")
                    .clicked()
                {
                    self.tab = Tab::WorldProgress;
                }
            });
            ui.separator();

            match self.tab {
                Tab::Inventory => Self::inventory_ui(
                    ui,
                    loaded,
                    &mut self.search,
                    &mut self.add_path,
                    &mut self.catalog,
                    &mut self.status,
                ),
                Tab::Equipment => Self::equipment_ui(ui, loaded, &self.catalog),
                Tab::WorldProgress => {
                    Self::world_progress_ui(ui, loaded, &self.catalog, &mut self.status)
                }
            }
        });
    }
}

impl QdSaveEditor {
    fn inventory_ui(
        ui: &mut egui::Ui,
        loaded: &mut LoadedSave,
        search: &mut String,
        add_path: &mut String,
        catalog: &mut ItemCatalog,
        status: &mut Option<(bool, String)>,
    ) {
        ui.group(|ui| {
            ui.horizontal(|ui| {
                ui.label("Search game items by name:");
                if ui.text_edit_singleline(&mut catalog.search).changed() {
                    catalog.selected_path = None;
                }
            });
            let needle = catalog.search.trim().to_lowercase();
            let matches: Vec<(String, String)> = catalog
                .items
                .iter()
                .filter(|item| {
                    needle.is_empty()
                        || item.name.to_lowercase().contains(&needle)
                        || item.path.to_lowercase().contains(&needle)
                })
                .map(|item| {
                    (
                        item.path.clone(),
                        catalog.display_name(&item.path).to_owned(),
                    )
                })
                .collect();
            let match_count = matches.len();
            let selected_text = catalog
                .selected_path
                .as_deref()
                .and_then(|path| {
                    matches
                        .iter()
                        .find(|(item_path, _)| item_path == path)
                        .map(|(item_path, name)| format!("{name} — {item_path}"))
                })
                .unwrap_or_else(|| "Select an item".to_owned());

            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("game_item_selection")
                    .selected_text(selected_text)
                    .show_ui(ui, |ui| {
                        for (path, name) in matches.iter().take(100) {
                            ui.selectable_value(
                                &mut catalog.selected_path,
                                Some(path.clone()),
                                format!("{name} — {path}"),
                            );
                        }
                    });
                if ui
                    .add_enabled(
                        catalog.selected_path.is_some(),
                        egui::Button::new("Add Selected Item"),
                    )
                    .clicked()
                {
                    if let Some(path) = catalog.selected_path.as_deref() {
                        let mut selected_path = path.to_owned();
                        Self::add_item(loaded, &mut selected_path, status);
                    }
                }
            });
            if catalog.items.is_empty() {
                ui.label("Load the game's main .pak file to search by item name.");
            } else {
                ui.label(format!(
                    "{} game items loaded; showing up to 100 of {match_count} matches.",
                    catalog.items.len()
                ));
            }
        });
        ui.collapsing("Add a custom asset path (advanced)", |ui| {
            ui.horizontal(|ui| {
                ui.text_edit_singleline(add_path);
                if ui.button("Add to Inventory").clicked() {
                    Self::add_item(loaded, add_path, status);
                }
            });
            ui.label("Example: /Game/Items/Weapons/BirdFlail/BirdFlail_Item.BirdFlail_Item");
        });
        ui.separator();
        ui.horizontal(|ui| {
            ui.label("Filter:");
            ui.text_edit_singleline(search);
            if ui.button("Clear").clicked() {
                search.clear();
            }
        });
        ui.separator();

        let needle = search.to_lowercase();
        let visible_items: Vec<usize> = loaded
            .items
            .iter()
            .enumerate()
            .filter_map(|(index, item)| {
                let label = catalog.display_name(&item.path);
                (needle.is_empty()
                    || item.path.to_lowercase().contains(&needle)
                    || label.to_lowercase().contains(&needle))
                .then_some(index)
            })
            .collect();
        egui::ScrollArea::vertical().show_rows(ui, 26.0, visible_items.len() + 1, |ui, rows| {
            egui::Grid::new("inventory_grid")
                .striped(true)
                .num_columns(3)
                .show(ui, |ui| {
                    for row in rows {
                        if row == 0 {
                            ui.strong("Item / Asset");
                            ui.strong("Quantity");
                            ui.strong("Weapon Level (enable to edit)");
                            ui.end_row();
                            continue;
                        }
                        let Some(item_index) = visible_items.get(row - 1) else {
                            continue;
                        };
                        let Some(item) = loaded.items.get_mut(*item_index) else {
                            continue;
                        };
                        let label = catalog.display_name(&item.path);
                        ui.label(label).on_hover_text(&item.path);
                        if ui
                            .add(
                                egui::DragValue::new(&mut item.quantity)
                                    .range(0..=editor::MAX_QUANTITY),
                            )
                            .changed()
                        {
                            *status = Some((true, "Changes have not been exported yet.".into()));
                        }
                        if is_main_weapon(&item.path) {
                            ui.horizontal(|ui| {
                                ui.checkbox(&mut item.edit_weapon_level, "");
                                if item.edit_weapon_level {
                                    ui.add(
                                        egui::DragValue::new(&mut item.weapon_level)
                                            .range(1..=editor::MAX_WEAPON_LEVEL),
                                    );
                                } else {
                                    ui.label("Not set");
                                }
                            });
                        } else {
                            ui.label("—");
                        }
                        ui.end_row();
                    }
                });
        });
    }

    fn equipment_ui(ui: &mut egui::Ui, loaded: &mut LoadedSave, catalog: &ItemCatalog) {
        ui.label("Choose equipment for each slot. Selected items are added to your inventory on export (minimum quantity: 1).");
        ui.add_space(8.0);

        let (items, slots) = (&loaded.items, &mut loaded.equipment);
        for category in [
            EquipmentCategory::Accessory,
            EquipmentCategory::ThrowingWeapon,
            EquipmentCategory::MainWeapon,
        ] {
            ui.strong(category.label());
            for slot in slots
                .iter_mut()
                .filter(|slot| equipment_category(slot.id) == Some(category))
            {
                let mut candidates: Vec<String> = items
                    .iter()
                    .filter(|item| item_fits_slot(slot.id, &item.path))
                    .map(|item| item.path.clone())
                    .collect();
                if let Some(path) = &slot.item_path {
                    if !candidates.contains(path) {
                        candidates.push(path.clone());
                    }
                }
                candidates.sort();

                ui.horizontal(|ui| {
                    ui.label(equipment_label(slot.id));
                    egui::ComboBox::from_id_salt(slot.id)
                        .selected_text(
                            slot.item_path
                                .as_deref()
                                .map(|path| catalog.display_name(path))
                                .unwrap_or("Empty"),
                        )
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut slot.item_path, None, "Empty");
                            for path in &candidates {
                                ui.selectable_value(
                                    &mut slot.item_path,
                                    Some(path.clone()),
                                    catalog.display_name(path),
                                )
                                .on_hover_text(path);
                            }
                        });
                });
            }
            ui.add_space(8.0);
        }

        ui.add_space(16.0);
        ui.label(
            "Equipment changes update both the equipment slot map and reverse equipment index.",
        );
    }

    fn world_progress_ui(
        ui: &mut egui::Ui,
        loaded: &mut LoadedSave,
        catalog: &ItemCatalog,
        status: &mut Option<(bool, String)>,
    ) {
        ui.label("Toggle unlocked teleporters, collected notes, and visited save points.");
        ui.label(
            "Entries not found in the loaded game data and the \"None\" placeholder are preserved.",
        );
        if catalog.world_progress.teleporters.is_empty()
            && catalog.world_progress.notes.is_empty()
            && catalog.world_progress.save_points.is_empty()
        {
            ui.label("Load Game Data... to list progress entries from the game's main .pak file.");
        }

        let progress = &mut loaded.world_progress;
        let mut changed = false;
        egui::ScrollArea::vertical()
            .max_height(480.0)
            .show(ui, |ui| {
                changed |= world_progress_group(
                    ui,
                    "Teleporters",
                    &catalog.world_progress.teleporters,
                    &mut progress.unlocked_teleporters,
                );
                changed |= world_progress_group(
                    ui,
                    "Collected Notes",
                    &catalog.world_progress.notes,
                    &mut progress.collected_notes,
                );
                changed |= world_progress_group(
                    ui,
                    "Visited Save Points",
                    &catalog.world_progress.save_points,
                    &mut progress.save_points_visited,
                );
            });
        if changed {
            *status = Some((
                true,
                "World progress changes have not been exported yet.".into(),
            ));
        }
    }
}

fn world_progress_group(
    ui: &mut egui::Ui,
    title: &str,
    candidates: &[WorldProgressItem],
    selected_paths: &mut Option<Vec<String>>,
) -> bool {
    let Some(selected_paths) = selected_paths else {
        ui.label(format!(
            "{title}: This save does not contain this progress field."
        ));
        return false;
    };
    let selected_count = candidates
        .iter()
        .filter(|candidate| selected_paths.contains(&candidate.path))
        .count();
    let mut changed = false;
    ui.collapsing(
        format!("{title} ({selected_count}/{} selected)", candidates.len()),
        |ui| {
            ui.horizontal(|ui| {
                if ui.button("Select all").clicked() {
                    for candidate in candidates {
                        editor::set_progress_value(selected_paths, &candidate.path, true);
                    }
                    changed = true;
                }
                if ui.button("Clear known").clicked() {
                    selected_paths.retain(|path| {
                        !candidates
                            .iter()
                            .any(|candidate| candidate.path.as_str() == path.as_str())
                    });
                    changed = true;
                }
            });
            for candidate in candidates {
                let mut enabled = selected_paths.contains(&candidate.path);
                ui.push_id(&candidate.path, |ui| {
                    if ui.checkbox(&mut enabled, &candidate.name).changed() {
                        editor::set_progress_value(selected_paths, &candidate.path, enabled);
                        changed = true;
                    }
                })
                .response
                .on_hover_text(&candidate.path);
            }

            let unknown_paths: Vec<String> = selected_paths
                .iter()
                .filter(|path| {
                    path.as_str() != "None"
                        && !candidates
                            .iter()
                            .any(|candidate| candidate.path.as_str() == path.as_str())
                })
                .cloned()
                .collect();
            if !unknown_paths.is_empty() {
                ui.separator();
                ui.strong("Unlisted entries");
                for path in unknown_paths {
                    let mut enabled = true;
                    if ui
                        .checkbox(&mut enabled, editor::item_label(&path))
                        .on_hover_text(&path)
                        .changed()
                    {
                        editor::set_progress_value(selected_paths, &path, enabled);
                        changed = true;
                    }
                }
            }
            if selected_paths.iter().any(|path| path == "None") {
                ui.label("The \"None\" placeholder is preserved.");
            }
        },
    );
    changed
}

fn default_output_name(source: &PathBuf) -> String {
    let stem = source
        .file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or("World0");
    format!("{stem}_edited.sav")
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([980.0, 720.0])
            .with_min_inner_size([760.0, 520.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Queen's Domain Save Editor",
        options,
        Box::new(|creation_context| {
            creation_context.egui_ctx.set_zoom_factor(1.25);
            Ok(Box::<QdSaveEditor>::default())
        }),
    )
}
