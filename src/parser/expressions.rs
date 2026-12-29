type E = Expression;

#[derive(Debug, PartialEq, Clone)]
pub enum Expression {
    // 基础
    Integer(i64),
    Float(f64),
    Char(char),
    String(String),
    Identifier(String),
    // 复合
    Expression(Box<E>),
    BinaryOperation(BinaryOperator, Box<E>, Box<E>),
    UnaryOperation(UnaryOperator, Box<E>),
    Assign(Box<E>, Box<E>),
    FunctionCalling(String, Option<Vec<E>>),
    MethodCalling(Box<E>, String, Option<Vec<E>>),
}

#[derive(Debug, PartialEq, Clone)]
pub enum BinaryOperator {
    Add,
    Sub,
    Mul,
    Div,
    Mod, // math
    Eq,
    Ne,
    Gt,
    Ge,
    Lt,
    Le, // compare
    And,
    Or, // logic
}

#[derive(Debug, PartialEq, Clone)]
pub enum UnaryOperator {
    Neg,
    Not,
}
