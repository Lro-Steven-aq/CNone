
use std::collections::HashMap;

use super::expressions::Expression;

pub struct Function {
    name:  String,
    slot: u64,

    params: Option<Vec<Expression>>,
}

pub struct FunctionSlotTable {
    pub table: HashMap<String, usize>,
}