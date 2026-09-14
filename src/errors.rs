use logos::Span;
use thiserror::Error;

use std;
///
/// 该模块的通用接口，应该可接收该模块所有的错误
pub trait IError {
    fn get_message(&self) -> String;
}


#[derive(Error, Debug, PartialEq, Clone)]
#[error("Lexer/Parser Error ,message: {message}, at {span:?}.")]
///
/// 对于词法/语法分析器的通用错误。
pub struct OError {
    message: String,
    span: Span,
}
impl IError for OError {
    fn get_message(&self) -> String {
        return self.message.clone();
    }
}

impl OError {
    pub fn new(msg: String, span: Span) -> Self {
        Self { message: msg, span }
    }
}



pub fn __execute_panic(errors: Vec<Box<dyn IError>>) {
    for error in errors {
        eprintln!("[Error]: {}", error.get_message())
    }
    std::process::exit(1);
}

///
/// 为了更加通用的设计。
/// 仅用于 ui 模块
#[derive(Error, Debug, PartialEq, Clone)]
#[error("UI Error ,message: {message}.")]
pub struct UError {
    pub message: String,
}
impl IError for UError {
    fn get_message(&self) -> String {
        self.message.clone()
    }
}