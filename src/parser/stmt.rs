use crate::parser::{expressions::Expression, variables::Variable};

type Condition = Expression;
type Block = Vec<Statement>;

#[derive(Debug, PartialEq, Clone)]
pub enum Statement {
    Expression(Expression),
    VariableDefinitions(Variable),
    /*
       there is no "return".
       because the variable table, where the variable stored is global.
    */
    While(Condition, Block),
    If(Condition, Block, Option<Block>),
    Block(Block),
}
