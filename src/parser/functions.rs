
use std::collections::HashMap;

use crate::parser::stmt::Statement;

use super::expressions::Expression;

pub struct Function {
    name:  String,
    slot: usize,

    params: Option<Vec<Expression>>,
    body: Vec<Statement>,
}
impl Function {
    pub fn new(name: String, 
        slot: usize, 
        params: Option<Vec<Expression>>, 
        body: Vec<Statement>) -> Self {
        Self { name, slot, params, body }
    }
}

pub struct FunctionSlotTable {
    pub table: HashMap<String, usize>,
}
