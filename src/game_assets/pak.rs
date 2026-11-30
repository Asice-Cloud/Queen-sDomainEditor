// Adapted from Skryvvara/qd-tools, Copyright (c) 2026 Skryvvara (MIT).

use super::{
    cursor::{Cur, Res},
    uasset::Asset,
};
use std::{
    cell::RefCell,
    collections::HashMap,
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

const FOOTER_SIZE: u64 = 221;
const PAK_MAGIC: u32 = 0x5A6F12E1;
const ENTRY_HEADER: u64 = 8 + 8 + 8 + 4 + 20 + 1 + 4;

pub struct Entry {
    offset: u64,
    size: u64,
    compressed: bool,
    encrypted: bool,
}

pub struct Pak {
    file: RefCell<File>,
    pub entries: HashMap<String, Entry>,
    pub project: String,
}

fn read_at(file: &mut File, offset: u64, length: u64) -> Res<Vec<u8>> {
    let length = usize::try_from(length).map_err(|_| "pak entry is too large")?;
    file.seek(SeekFrom::Start(offset))
        .map_err(|error| error.to_string())?;
    let mut buffer = vec![0u8; length];
    file.read_exact(&mut buffer)
        .map_err(|error| error.to_string())?;
    Ok(buffer)
}

fn decode_entry(encoded: &[u8], offset: usize) -> Res<Entry> {
    let mut cursor = Cur::at(encoded, offset);
    let bits = cursor.u32()?;
    if bits & 0x3f == 0x3f {
        cursor.u32()?;
    }
    let encrypted = (bits >> 22) & 1 == 1;
    let method = (bits >> 23) & 0x3f;
    let read = |cursor: &mut Cur, is_32_bit: bool| -> Res<u64> {
        if is_32_bit {
            Ok(cursor.u32()? as u64)
        } else {
            cursor.u64()
        }
    };
    let offset = read(&mut cursor, (bits >> 31) & 1 == 1)?;
    let size = read(&mut cursor, (bits >> 30) & 1 == 1)?;
    Ok(Entry {
        offset,
        size,
        compressed: method != 0,
        encrypted,
    })
}

impl Pak {
    pub fn open(path: &Path) -> Res<Pak> {
        let mut file = File::open(path).map_err(|error| format!("{}: {error}", path.display()))?;
        let length = file.metadata().map_err(|error| error.to_string())?.len();
        if length < FOOTER_SIZE {
            return Err("File is too small to be a PAK archive".into());
        }

        let footer = read_at(&mut file, length - FOOTER_SIZE, FOOTER_SIZE)?;
        let mut cursor = Cur::new(&footer);
        cursor.skip(16)?;
        let index_encrypted = cursor.u8()?;
        let magic = cursor.u32()?;
        let version = cursor.i32()?;
        let index_offset = cursor.u64()?;
        let index_size = cursor.u64()?;
        if magic != PAK_MAGIC {
            return Err(
                "Unsupported PAK format (expected an Unreal Engine 4.25+ v11 footer)".into(),
            );
        }
        if version < 10 {
            return Err(format!("Unsupported PAK version {version}"));
        }
        if index_encrypted != 0 {
            return Err("The PAK index is encrypted".into());
        }

        let index = read_at(&mut file, index_offset, index_size)?;
        let mut cursor = Cur::new(&index);
        let mount = cursor.fstring()?;
        cursor.i32()?;
        cursor.u64()?;
        if cursor.i32()? != 0 {
            cursor.skip(8 + 8 + 20)?;
        }
        if cursor.i32()? == 0 {
            return Err("The PAK archive has no full directory index".into());
        }
        let directory_offset = cursor.u64()?;
        let directory_size = cursor.u64()?;
        cursor.skip(20)?;
        let encoded_size = cursor.i32()?;
        if encoded_size < 0 {
            return Err("The PAK archive has an invalid encoded entry table".into());
        }
        let encoded = cursor.take(encoded_size as usize)?.to_vec();

        let directory_index = read_at(&mut file, directory_offset, directory_size)?;
        let mut cursor = Cur::new(&directory_index);
        let mount = mount.trim_start_matches("../").to_owned();
        let mut entries = HashMap::new();
        let directories = cursor.i32()?;
        if !(0..=1_000_000).contains(&directories) {
            return Err("The PAK archive has an invalid directory count".into());
        }
        for _ in 0..directories {
            let directory = cursor.fstring()?;
            let files = cursor.i32()?;
            if !(0..=1_000_000).contains(&files) {
                return Err("The PAK archive has an invalid file count".into());
            }
            for _ in 0..files {
                let name = cursor.fstring()?;
                let entry_offset = cursor.i32()?;
                if entry_offset < 0 {
                    continue;
                }
                let entry = decode_entry(&encoded, entry_offset as usize)?;
                entries.insert(
                    format!("{}{}{}", mount, directory.trim_start_matches('/'), name),
                    entry,
                );
            }
        }

        let project = entries
            .keys()
            .find_map(|key| {
                key.strip_suffix("/Config/DefaultEngine.ini")
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| "QueensDomain".to_owned());

        Ok(Pak {
            file: RefCell::new(file),
            entries,
            project,
        })
    }

    pub fn read(&self, path: &str) -> Res<Vec<u8>> {
        let entry = self
            .entries
            .get(path)
            .ok_or_else(|| format!("{path} not found in PAK archive"))?;
        if entry.compressed || entry.encrypted {
            return Err(format!("{path} is compressed or encrypted (unsupported)"));
        }
        read_at(
            &mut self.file.borrow_mut(),
            entry.offset + ENTRY_HEADER,
            entry.size,
        )
    }

    pub fn game_path(&self, pak_path: &str) -> Option<String> {
        let prefix = format!("{}/Content/", self.project);
        let rest = pak_path.strip_prefix(&prefix)?;
        let rest = rest.rsplit_once('.').map(|(path, _)| path).unwrap_or(rest);
        Some(format!("/Game/{rest}"))
    }

    pub fn asset(&self, game_path: &str) -> Res<Asset> {
        let package = game_path.split('.').next().unwrap_or(game_path);
        let content_path = format!(
            "{}/Content/{}",
            self.project,
            package
                .strip_prefix("/Game/")
                .unwrap_or(package.trim_start_matches('/'))
        );
        let header_path = if self.entries.contains_key(&format!("{content_path}.umap")) {
            format!("{content_path}.umap")
        } else {
            format!("{content_path}.uasset")
        };
        let header = self.read(&header_path)?;
        let export_path = format!("{content_path}.uexp");
        let export = if self.entries.contains_key(&export_path) {
            self.read(&export_path)?
        } else {
            Vec::new()
        };
        Asset::parse(header, &export)
    }
}
