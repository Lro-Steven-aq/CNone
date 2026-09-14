use std::collections::HashMap;
use std::ops::Range;

use logos::Span;

use crate::errors::OError;
use crate::parser::expressions::Expression;
use crate::parser::functions::FunctionSlotTable;
use crate::parser::stmt::Statement;
use crate::parser::variables::{
    Variable,
    VariableSlotTable, 
    VariableValueVector,
};
use crate::types::Type;
use crate::value::Value;

use super::lexer::Token;
use super::functions::Function;

pub const SEED: u64 = 0;


pub struct Program {
    tokens: Vec<(Token, Span)>,
    current: usize,

    functions: Vec<Function>,
    function_slot_table: FunctionSlotTable,
    function_index: usize,
    variable_slot_table: VariableSlotTable,
    variable_value_vector: VariableValueVector,    // [(Type, Value)]
    variable_index: usize,

    errors: Vec<OError>,  // collection of errors
}
impl Program {
    pub fn new(tokens: Vec<(Token, Span)>) -> Self {
        Self { 
            tokens, 
            current: 0,
            functions: Vec::new(), 

            function_slot_table: FunctionSlotTable { 
                table: HashMap::new(), 
            },
            function_index: 0,
            variable_slot_table: VariableSlotTable { 
                table: HashMap::new(), 
            },
            variable_value_vector: VariableValueVector { 
                vector: Vec::new(),
            },
            variable_index: 0,
            errors: Vec::new(),
        }
    }

    pub fn parse(&mut self) {
        while !self.is_eof() {
            match self.parse_variables() {
                Ok(()) => {},
                Err(e) => self.errors.push(e),
            }
            match self.parse_functions() {
                Ok(()) => {},
                Err(e) => self.errors.push(e),
            }
        }
    }

    fn parse_variables(&mut self) -> Result<(), OError> {
        if self.peek() == Token::Var {
            self.variable_index += 1;

            self.next();
            let identifier = self.expect_identifier()?;
            let slot = self.variable_index;
            self.variable_slot_table.table.insert(identifier.clone(), slot);
            let typ = self.parse_type()?;
            let value = self.parse_type_value()?;
            self.variable_value_vector.vector.push((typ, value));
        }
        Ok(())
    }

    fn parse_functions(&mut self) -> Result<(), OError> {
        /*
        function hello(int i) {
            print(i);
        }
         */
        if self.peek() == Token::Function {
            self.function_index += 1;

            self.next();
            let function_name = self.expect_identifier()?;
            self.expect(Token::LParen)?;
            self.parse_function_params()?;
            self.expect(Token::RParen);
            let slot = self.function_index;
            self.function_slot_table.table.insert(function_name.clone(), slot);
            self.expect(Token::LBrace)?;
            self.parse_function_body()?;
            self.expect(Token::RBrace)?;
            // let function = Function::new(name, slot, params, body)
            unimplemented!("Unfinished.")
        } 
        Ok(())
    }

    fn parse_type_value(&mut self) -> Result<Value, OError> {
        let typ = self.peek();

        self.next();
        match typ {
            Token::CharValue(ch) => Ok(Value::new(ch.to_string())),
            Token::IntegerValue(int) => Ok(Value::new(int.to_string())),
            Token::FloatValue(float) => Ok(Value::new(float.to_string())),
            _ => Err(OError::new(format!("[Unknown Type]: {:?}", typ), self.peek_span()))
        }
    }

    fn parse_type(&mut self) -> Result<Type, OError> {
        let typ = self.peek();
        let span = self.peek_span();

        self.next();
        match typ {
            Token::Char => Ok(Type::CHAR),
            Token::Integer => Ok(Type::INT),
            Token::Float => Ok(Type::FLOAT),
            _ => Err(OError::new(format!("Unknown/Unsupported Type: {:?}", typ), span))
        }
    }

    fn parse_function_params(&mut self) -> Result<Vec<(Type, String)>, OError> {
        // type1 para1, type2 para2
        let mut params = Vec::new();
        while self.peek() != Token::RParen {
            let typ = self.parse_type()?;
            let param = self.expect_identifier()?;
            params.push((typ, param));
            self.next();
        }
        Ok(params)
    }

    fn parse_function_body(&mut self) -> Result<(), OError> {
        self.parse_statements()?;
        Ok(())
    }

    fn parse_statements(&mut self) -> Result<(), OError> {
        // let k = self.peek();
        // match k {
        //     Token::Identifier(identifier) => {
        //         self.next();
        //         if self.peek() == Token::Assign {
        //             self.parse_assign()?;
        //         } else {
        //             self.parse_variable_value()?;
        //         }
        //     }
        //     Token::IntegerValue(int) => {}
        //     Token::CharValue(ch) => {}
        //     Token::FloatValue(float) => {}

        // }
        // Ok(())
        unimplemented!()
    }

    fn build_expression(&mut self) -> Result<Expression, OError> {
        unimplemented!()
    }

    fn build_statement(&mut self) -> Result<Statement, OError> {
        unimplemented!()
    }
}


impl Program {
    // functions here should return {Result<T, U>} if error may occur.
    fn expect(&mut self, token: Token) -> Result<(), OError> {
        let t = self.peek();
        if t == token {
            self.next();
            Ok(())
        } else {
            Err(
                OError::new(
                    format!(
                        "Expected {:?}, found {:?}.", token, t
                    ), 
                    self.peek_span()
                ))
        }
    }

    fn expect_identifier(&mut self) -> Result<String, OError> {
        let current = self.peek();
        let span = self.peek_span();

        self.next();
        match current {
            Token::Identifier(identifier) => {
                self.next();
                Ok(identifier)
            }
            _ => {
                Err(OError::new(format!("Expected identifier at {:?}", span), span))
            }
        }
    }

    fn peek(&mut self) -> Token {
        self.tokens.get(self.current).expect("Out of range").0.clone()
    }

    fn next(&mut self) {
        self.current += 1;
    }

    fn peek_span(&mut self) -> Range<usize> {
        self.tokens.get(self.current).expect("Out of range").1.clone()
    }

    fn is_eof(&mut self) -> bool {
        self.peek() == Token::EOF
    }
}