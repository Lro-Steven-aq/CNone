use std::collections::HashMap;

use super::super::types::Type;
use super::super::value::Value;
use super::expressions::Expression;

#[derive(Debug, PartialEq, Clone)]
pub struct Variable {
    pub typ: Type,
    pub name: String,
    /// `None` means the variable is only declared and uses the zero value
    /// for its type.
    pub init: Option<Expression>,
}

impl Variable {
    pub fn new(typ: Type, name: String, init: Option<Expression>) -> Self {
        Self { typ, name, init }
    }
}

#[derive(Debug, PartialEq, Clone)]
pub struct VariableSlotTable {
    pub table: HashMap<String, usize>,
}

#[derive(Debug, PartialEq, Clone)]
pub struct VariableValueVector {
    pub vector: Vec<(Type, Value)>,
}
