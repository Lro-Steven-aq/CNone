use chumsky::Parser;

use crate::lexer::operators::Operator;


pub enum Expr {
    Number(i128),
    BinaryOp(Box<Expr>, Operator, Box<Expr>),
}

pub fn parse() -> impl Parser {
    unimplemented!()
}