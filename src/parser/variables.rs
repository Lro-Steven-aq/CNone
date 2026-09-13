use std::collections::HashMap;

use super::super::types::Type;
use super::super::value::Value;



pub struct Variable {
    typ: Type,
    name: String,
}

pub struct VariableSlotTable {
    pub table: HashMap<String, usize>,
}

pub struct VariableValueTable {
    pub table: Vec<Value>
}
