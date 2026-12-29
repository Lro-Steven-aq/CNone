pub mod expressions;
pub mod functions;
pub mod program;
pub mod stmt;
pub mod variables;

use std::ops::Range;

use crate::lexer::Token;
use crate::parser::program::Program;

pub fn parse(tokenstream: Vec<(Token, Range<usize>)>) -> Program {
    program::parse(tokenstream)
}
