use std::collections::HashMap;

use logos::Span;

use crate::parser::functions::FunctionSlotTable;
use crate::parser::variables::{
    Variable,
    VariableSlotTable, 
    VariableValueTable
};

use super::lexer::Token;
use super::functions::Function;

pub struct Program {
    tokens: Vec<(Token, Span)>,

    functions: Vec<Function>,
    global_variables: Vec<Variable>,
    function_slot_table: FunctionSlotTable,
    variable_slot_table: VariableSlotTable,
    variable_value_table: VariableValueTable,
}
impl Program {
    pub fn new(tokens: Vec<(Token, Span)>) -> Self {
        Self { 
            tokens, 
            functions: Vec::new(), 
            global_variables: Vec::new(),
            function_slot_table: FunctionSlotTable { 
                table: HashMap::new(), 
            },
            variable_slot_table: VariableSlotTable { 
                table: HashMap::new(), 
            },
            variable_value_table: VariableValueTable { 
                table: Vec::new(),
            }
        }
    }

    pub fn parse(&mut self) {
        unimplemented!()
    }

}