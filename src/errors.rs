use logos::Span;
use thiserror::Error;

use std;
pub trait IError {
    fn get_message(&self) -> String;
}


#[derive(Error, Debug, PartialEq, Clone)]
#[error("Lexer Error ,message: {message}, at {span:?}.")]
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

#[test]
fn test_error() {

}