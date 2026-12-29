use logos::Span;
use thiserror::Error;

use std;

#[derive(Error, Debug, PartialEq, Clone)]
#[error("Lexer/Parser Error ,message: {message}, at {span:?}.")]
///
/// 对于词法/语法分析器的通用错误。
pub struct CompilerError {
    message: String,
    span: Span,
}
impl CompilerError {
    fn get_message(&self) -> String {
        return self.message.clone();
    }

    pub fn new(msg: &'static str, span: Span) -> Self {
        Self {
            message: msg.to_string(),
            span,
        }
    }
    pub fn from_string(c: String, span: Span) -> Self {
        Self { message: c, span }
    }
}
