mod stmt;
mod program;
mod functions;
mod expressions;
mod variables;


use std::ops::Range;
use std::process;

use crate::lexer::Token;
use crate::parser::program::Program;

use super::errors::OError;
use super::errors::IError;
use super::lexer;


fn parse_program(tokenstream: Vec<(Token, Range<usize>)>) -> Program {
    let mut program = Program::new(tokenstream);
    program.parse();
    program
}

pub fn parse(tokenstream: Vec<(Token, Range<usize>)>) -> Program {
    parse_program(tokenstream)
}

#[test]
fn test_execute_panic() {
    use logos::Span;

    let errors: Vec<Box<dyn IError>> = vec![
        Box::new(OError::new("msg".to_string(), Span { start: 0, end: 9})),
        Box::new(OError::new("msg8".to_string(), Span { start: 10, end: 29})),
        Box::new(OError::new("?<>!@{".to_string(), Span { start: 30, end: 50})),
    ];
    // __execute_panic(errors);
}