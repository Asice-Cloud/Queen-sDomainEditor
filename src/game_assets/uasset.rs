// Adapted from Skryvvara/qd-tools, Copyright (c) 2026 Skryvvara (MIT).

use super::{
    cursor::{Cur, Res},
    value::Value,
};

pub struct Import {
    class_name: String,
    name: String,
    outer: i32,
}

pub struct Export {
    class: i32,
    pub name: String,
    pub size: usize,
    pub off: usize,
}

pub struct Asset {
    bytes: Vec<u8>,
    names: Vec<String>,
    imports: Vec<Import>,
    pub exports: Vec<Export>,
}

const PACKAGE_TAG: u32 = 0x9E2A83C1;
const PKG_FILTER_EDITOR_ONLY: u32 = 0x8000_0000;

impl Asset {
    pub fn parse(header: Vec<u8>, export_data: &[u8]) -> Res<Asset> {
        let mut bytes = header;
        bytes.extend_from_slice(export_data);

        let (names, imports, exports) = {
            let mut cursor = Cur::new(&bytes);
            if cursor.u32()? != PACKAGE_TAG {
                return Err("Not an Unreal package".into());
            }
            let legacy = cursor.i32()?;
            if legacy != -4 {
                cursor.i32()?;
            }
            cursor.i32()?;
            cursor.i32()?;
            let custom_versions = cursor.i32()?;
            if !(0..=1000).contains(&custom_versions) {
                return Err("Invalid custom version count".into());
            }
            cursor.skip(custom_versions as usize * 20)?;
            cursor.i32()?;
            cursor.fstring()?;
            let flags = cursor.u32()?;
            let name_count = cursor.i32()?;
            let name_offset = cursor.i32()?;
            if flags & PKG_FILTER_EDITOR_ONLY == 0 {
                cursor.fstring()?;
            }
            cursor.i32()?;
            cursor.i32()?;
            let export_count = cursor.i32()?;
            let export_offset = cursor.i32()?;
            let import_count = cursor.i32()?;
            let import_offset = cursor.i32()?;
            if !(0..=1_000_000).contains(&name_count)
                || !(0..=1_000_000).contains(&export_count)
                || !(0..=1_000_000).contains(&import_count)
                || name_offset < 0
                || export_offset < 0
                || import_offset < 0
            {
                return Err("Invalid Unreal package table".into());
            }

            let mut names = Vec::with_capacity(name_count as usize);
            let mut cursor = Cur::at(&bytes, name_offset as usize);
            for _ in 0..name_count {
                names.push(cursor.fstring()?);
                cursor.skip(4)?;
            }
            let fname = |index: i32, number: i32| -> String {
                let base = names.get(index as usize).cloned().unwrap_or_default();
                if number > 0 {
                    format!("{base}_{}", number - 1)
                } else {
                    base
                }
            };

            let mut imports = Vec::with_capacity(import_count as usize);
            let mut cursor = Cur::at(&bytes, import_offset as usize);
            for _ in 0..import_count {
                cursor.skip(8)?;
                let class_name_index = cursor.i32()?;
                let class_name_number = cursor.i32()?;
                let outer = cursor.i32()?;
                let name_index = cursor.i32()?;
                let name_number = cursor.i32()?;
                imports.push(Import {
                    class_name: fname(class_name_index, class_name_number),
                    name: fname(name_index, name_number),
                    outer,
                });
            }

            let mut exports = Vec::with_capacity(export_count as usize);
            for index in 0..export_count as usize {
                let entry_offset = (export_offset as usize)
                    .checked_add(index.checked_mul(104).ok_or("Export table size overflow")?)
                    .ok_or("Export table offset overflow")?;
                let mut cursor = Cur::at(&bytes, entry_offset);
                let class = cursor.i32()?;
                cursor.i32()?;
                cursor.i32()?;
                cursor.i32()?;
                let name_index = cursor.i32()?;
                let name_number = cursor.i32()?;
                cursor.u32()?;
                let size = cursor.i64()?;
                let off = cursor.i64()?;
                exports.push(Export {
                    class,
                    name: fname(name_index, name_number),
                    size: usize::try_from(size.max(0)).map_err(|_| "Export size overflow")?,
                    off: usize::try_from(off.max(0)).map_err(|_| "Export offset overflow")?,
                });
            }
            (names, imports, exports)
        };

        Ok(Asset {
            bytes,
            names,
            imports,
            exports,
        })
    }

    fn fname(&self, index: i32, number: i32) -> Res<String> {
        let base = self
            .names
            .get(index as usize)
            .ok_or_else(|| format!("Invalid name index {index}"))?;
        Ok(if number > 0 {
            format!("{base}_{}", number - 1)
        } else {
            base.clone()
        })
    }

    fn import_path(&self, index: usize) -> String {
        let Some(import) = self.imports.get(index) else {
            return String::new();
        };
        if import.outer < 0 {
            if let Some(outer) = self.imports.get((-import.outer - 1) as usize) {
                if outer.class_name == "Package" {
                    return format!("{}.{}", outer.name, import.name);
                }
            }
        }
        import.name.clone()
    }

    fn object_ref(&self, index: i32) -> Value {
        if index < 0 {
            Value::Str(self.import_path((-index - 1) as usize))
        } else if index > 0 {
            self.exports
                .get(index as usize - 1)
                .map(|export| Value::Str(export.name.clone()))
                .unwrap_or(Value::Null)
        } else {
            Value::Null
        }
    }

    pub fn class_of(&self, export: &Export) -> (String, String) {
        if export.class < 0 {
            let index = (-export.class - 1) as usize;
            let name = self
                .imports
                .get(index)
                .map(|import| import.name.clone())
                .unwrap_or_default();
            (name, self.import_path(index))
        } else if export.class > 0 {
            let name = self
                .exports
                .get(export.class as usize - 1)
                .map(|entry| entry.name.clone())
                .unwrap_or_default();
            (name.clone(), name)
        } else {
            (String::new(), String::new())
        }
    }

    pub fn export_props(&self, export: &Export) -> Res<Value> {
        if export.off >= self.bytes.len() {
            return Err("Export starts outside the Unreal package".into());
        }
        let mut parser = Parser {
            asset: self,
            cursor: Cur::at(&self.bytes, export.off),
        };
        parser.props(Some(export.off.saturating_add(export.size)))
    }

    pub fn parser_at(&self, offset: usize) -> Parser<'_> {
        Parser {
            asset: self,
            cursor: Cur::at(&self.bytes, offset),
        }
    }
}

pub struct Parser<'a> {
    asset: &'a Asset,
    pub cursor: Cur<'a>,
}

impl<'a> Parser<'a> {
    fn name(&mut self) -> Res<String> {
        let index = self.cursor.i32()?;
        let number = self.cursor.i32()?;
        if index < 0 {
            return Err("Negative name index".into());
        }
        self.asset.fname(index, number)
    }

    fn end_of(&self, size: usize) -> Res<usize> {
        let end = self
            .cursor
            .p
            .checked_add(size)
            .ok_or("Property size overflow")?;
        if end > self.cursor.b.len() {
            Err("Property overruns Unreal package".into())
        } else {
            Ok(end)
        }
    }

    pub fn props(&mut self, end: Option<usize>) -> Res<Value> {
        let mut fields = Vec::new();
        loop {
            if end.is_some_and(|end| self.cursor.p >= end) {
                break;
            }
            let name = self.name()?;
            if name == "None" {
                break;
            }
            let property_type = self.name()?;
            let size = self.cursor.i32()?;
            let index = self.cursor.i32()?;
            if size < 0 {
                return Err("Negative property size".into());
            }
            let key = if index == 0 {
                name
            } else {
                format!("{name}[{index}]")
            };
            fields.push((key, self.property(&property_type, size as usize)?));
        }
        Ok(Value::Struct(fields))
    }

    fn property(&mut self, property_type: &str, size: usize) -> Res<Value> {
        match property_type {
            "BoolProperty" => {
                let value = self.cursor.u8()?;
                self.cursor.u8()?;
                Ok(Value::Bool(value != 0))
            }
            "StructProperty" => {
                let struct_type = self.name()?;
                self.cursor.skip(16)?;
                self.cursor.u8()?;
                let end = self.end_of(size)?;
                let value = self.struct_value(&struct_type).unwrap_or(Value::Null);
                self.cursor.p = end;
                Ok(value)
            }
            "ByteProperty" => {
                let enum_type = self.name()?;
                self.cursor.u8()?;
                let end = self.end_of(size)?;
                let value = if enum_type == "None" {
                    if size == 1 {
                        Value::Int(self.cursor.u8()? as i64)
                    } else {
                        Value::Null
                    }
                } else {
                    self.name().map(Value::Str).unwrap_or(Value::Null)
                };
                self.cursor.p = end;
                Ok(value)
            }
            "EnumProperty" => {
                self.name()?;
                self.cursor.u8()?;
                let end = self.end_of(size)?;
                let value = self.name().map(Value::Str).unwrap_or(Value::Null);
                self.cursor.p = end;
                Ok(value)
            }
            "MapProperty" => {
                let key_type = self.name()?;
                let value_type = self.name()?;
                self.cursor.u8()?;
                let end = self.end_of(size)?;
                let value = self
                    .map_value(&key_type, &value_type)
                    .unwrap_or(Value::Null);
                self.cursor.p = end;
                Ok(value)
            }
            "ArrayProperty" | "SetProperty" => {
                let item_type = self.name()?;
                self.cursor.u8()?;
                let end = self.end_of(size)?;
                let value = self
                    .array_value(&item_type, property_type == "SetProperty")
                    .unwrap_or(Value::Null);
                self.cursor.p = end;
                Ok(value)
            }
            _ => {
                self.cursor.u8()?;
                let end = self.end_of(size)?;
                let value = self.simple(property_type).unwrap_or(Value::Null);
                self.cursor.p = end;
                Ok(value)
            }
        }
    }

    fn count(&mut self) -> Res<usize> {
        let count = self.cursor.i32()?;
        if count < 0 || count as usize > self.cursor.remaining() {
            return Err(format!("Invalid collection size {count}"));
        }
        Ok(count as usize)
    }

    fn map_value(&mut self, key_type: &str, value_type: &str) -> Res<Value> {
        if self.cursor.i32()? != 0 {
            return Err("Maps with removed keys are unsupported".into());
        }
        let count = self.count()?;
        let mut values = Vec::with_capacity(count);
        for _ in 0..count {
            let key = if key_type == "StructProperty" {
                self.props(None)?
            } else {
                self.simple(key_type)?
            };
            let value = if value_type == "StructProperty" {
                self.props(None)?
            } else {
                self.simple(value_type)?
            };
            values.push((key, value));
        }
        Ok(Value::Map(values))
    }

    fn array_value(&mut self, item_type: &str, is_set: bool) -> Res<Value> {
        if is_set && self.cursor.i32()? != 0 {
            return Err("Sets with removed keys are unsupported".into());
        }
        let count = self.count()?;
        let mut values = Vec::with_capacity(count);
        if item_type == "StructProperty" {
            if is_set {
                return Err("Struct sets are unsupported".into());
            }
            self.name()?;
            self.name()?;
            self.cursor.skip(8)?;
            let struct_type = self.name()?;
            self.cursor.skip(17)?;
            for _ in 0..count {
                values.push(self.struct_value(&struct_type)?);
            }
        } else {
            for _ in 0..count {
                values.push(self.simple(item_type)?);
            }
        }
        Ok(Value::Array(values))
    }

    fn text(&mut self) -> Res<Value> {
        self.cursor.i32()?;
        match self.cursor.u8()? {
            255 => {
                let has_text = self.cursor.i32()?;
                Ok(Value::Str(if has_text != 0 {
                    self.cursor.fstring()?
                } else {
                    String::new()
                }))
            }
            0 => {
                self.cursor.fstring()?;
                self.cursor.fstring()?;
                Ok(Value::Str(self.cursor.fstring()?))
            }
            11 => {
                self.name()?;
                Ok(Value::Str(format!("@{}", self.cursor.fstring()?)))
            }
            history => Err(format!("Unsupported text history {history}")),
        }
    }

    fn simple(&mut self, property_type: &str) -> Res<Value> {
        Ok(match property_type {
            "IntProperty" => Value::Int(self.cursor.i32()? as i64),
            "Int8Property" => Value::Int(self.cursor.u8()? as i8 as i64),
            "Int16Property" | "UInt16Property" => Value::Int(self.cursor.i16()? as i64),
            "UInt32Property" => Value::Int(self.cursor.u32()? as i64),
            "Int64Property" | "UInt64Property" => Value::Int(self.cursor.i64()?),
            "FloatProperty" => Value::Float(self.cursor.f32()? as f64),
            "DoubleProperty" => Value::Float(self.cursor.f64()?),
            "NameProperty" | "EnumProperty" => Value::Str(self.name()?),
            "ObjectProperty" | "ClassProperty" | "InterfaceProperty" | "WeakObjectProperty" => {
                self.asset.object_ref(self.cursor.i32()?)
            }
            "StrProperty" => Value::Str(self.cursor.fstring()?),
            "TextProperty" => self.text()?,
            "BoolProperty" | "ByteProperty" => Value::Int(self.cursor.u8()? as i64),
            "SoftObjectProperty" | "SoftClassProperty" => {
                let path = self.name()?;
                self.cursor.fstring()?;
                Value::Str(path)
            }
            _ => return Err(format!("Unsupported property type {property_type}")),
        })
    }

    fn floats(&mut self, count: usize) -> Res<Value> {
        let mut values = Vec::with_capacity(count);
        for _ in 0..count {
            values.push(Value::Float(self.cursor.f32()? as f64));
        }
        Ok(Value::Array(values))
    }

    fn struct_value(&mut self, struct_type: &str) -> Res<Value> {
        match struct_type {
            "Vector" | "Rotator" => self.floats(3),
            "Quat" | "LinearColor" | "Vector4" | "Plane" => self.floats(4),
            "Vector2D" => self.floats(2),
            "Guid" => {
                let bytes = self.cursor.take(16)?;
                Ok(Value::Str(
                    bytes.iter().map(|byte| format!("{byte:02x}")).collect(),
                ))
            }
            "IntPoint" => Ok(Value::Array(vec![
                Value::Int(self.cursor.i32()? as i64),
                Value::Int(self.cursor.i32()? as i64),
            ])),
            "Color" => Ok(Value::Int(self.cursor.u32()? as i64)),
            "DateTime" | "Timespan" | "FrameNumber" => Ok(Value::Int(self.cursor.i64()?)),
            "Box" => {
                self.cursor.skip(25)?;
                Ok(Value::Null)
            }
            "Box2D" => {
                self.cursor.skip(17)?;
                Ok(Value::Null)
            }
            "GameplayTagContainer" => {
                let count = self.count()?;
                let mut values = Vec::with_capacity(count);
                for _ in 0..count {
                    values.push(Value::Str(self.name()?));
                }
                Ok(Value::Array(values))
            }
            "SoftObjectPath" | "SoftClassPath" => {
                let path = self.name()?;
                self.cursor.fstring()?;
                Ok(Value::Str(path))
            }
            _ => self.props(None),
        }
    }
}
