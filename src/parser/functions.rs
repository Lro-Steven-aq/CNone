use std::collections::HashMap;

use crate::parser::stmt::Statement;
use crate::types::Type;

#[derive(Debug, PartialEq, Clone)]
pub struct Function {
    pub name: String,
    pub return_type: Option<Type>,
    pub params: Vec<(Type, String)>,
    pub body: Vec<Statement>,
}

impl Function {
    pub fn new(
        name: String,
        return_type: Option<Type>,
        params: Vec<(Type, String)>,
        body: Vec<Statement>,
    ) -> Self {
        Self {
            name,
            return_type,
            params,
            body,
        }
    }
}

#[derive(Debug, PartialEq, Clone)]
pub struct FunctionSlotTable {
    pub table: HashMap<String, usize>,
}
