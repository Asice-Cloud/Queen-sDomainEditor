// Adapted from Skryvvara/qd-tools, Copyright (c) 2026 Skryvvara (MIT).
#![allow(dead_code)]

#[derive(Clone, Debug)]
pub enum Value {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Array(Vec<Value>),
    Map(Vec<(Value, Value)>),
    Struct(Vec<(String, Value)>),
}

static EMPTY_ARRAY: [Value; 0] = [];
static EMPTY_MAP: [(Value, Value); 0] = [];

impl Value {
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Struct(fields) => fields.iter().find(|(name, _)| name == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn get_prefix(&self, prefix: &str) -> Option<&Value> {
        match self {
            Value::Struct(fields) => fields
                .iter()
                .find(|(name, _)| name.starts_with(prefix))
                .map(|(_, value)| value),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Value::Int(value) => Some(*value),
            Value::Float(value) => Some(*value as i64),
            Value::Bool(value) => Some(*value as i64),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Int(value) => Some(*value as f64),
            Value::Float(value) => Some(*value),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(value) => Some(*value),
            Value::Int(value) => Some(*value != 0),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_array(&self) -> &[Value] {
        match self {
            Value::Array(values) => values,
            _ => &EMPTY_ARRAY,
        }
    }

    pub fn as_map(&self) -> &[(Value, Value)] {
        match self {
            Value::Map(values) => values,
            _ => &EMPTY_MAP,
        }
    }

    pub fn as_vec3(&self) -> Option<[f64; 3]> {
        let values = self.as_array();
        if values.len() == 3 {
            Some([
                values[0].as_f64()?,
                values[1].as_f64()?,
                values[2].as_f64()?,
            ])
        } else {
            None
        }
    }
}
