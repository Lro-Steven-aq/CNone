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
fn test_parse() {
    unimplemented!()
}