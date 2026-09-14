use std::ops::Range;

use logos::Logos;
use super::errors;

#[derive(Logos, Debug, Clone, PartialEq)]
#[logos(skip r"[ \t\r\n\f]")]
#[logos(skip r"//.*?[\n]")]
pub enum Token {
    // Keyword(Keyword),
    // Type(Type),
    // Constant(Literal),
    // Identifier(String),
    // Symbol(Symbol),
    // Operator(Operator),
    // EOF, // end of file.

    // Keywords
    #[token("function")]
    Function,

    #[token("if")]
    If,

    #[token("var")]
    Var,

    #[token("while")]
    While,

    // Types
    #[token("int")]
    Integer,

    #[token("char")]
    Char,

    #[token("float")]
    Float,

    // Symbols
    #[token(";")]
    Semicolon,  // ;

    #[token("(")]
    LParen,     // (

    #[token(")")]
    RParen,     // )

    #[token("{")]
    LBrace,     // {

    #[token("}")]
    RBrace,     // }

    #[token("+")]
    Plus,

    #[token("-")]
    Minus,

    #[token("*")]
    Star,

    #[token("/")]
    Slash,

    #[token("=")]
    Assign,

    // Conditions
    #[token("==")]
    Eq,

    #[token("!=")]
    Neq,

    #[token(">")]
    Gt,

    #[token(">=")]
    Ge,

    #[token("<")]
    Lt,

    #[token("<=")]
    Le,

    // Identifiers and values
    #[regex("[0-9]+", |lex| {
        lex.slice().parse().ok()
    })]
    IntegerValue(i64),

    #[regex("[0-9]+\\.[0-9]+", |lex| {
        lex.slice().parse().ok()
    })]
    FloatValue(f64),

    #[regex("\\'.\\'", |lex| {
        let s = lex.slice();
        s[1..s.len()-1].parse().ok()
    })]
    CharValue(char),

    #[regex(r"[a-zA-Z_][0-9a-zA-Z_]*?", |lex| {
        lex.slice().to_string()
    })]
    Identifier(String),

    #[end]
    EOF,
}

pub fn tokenize(input: &str) -> Result<Vec<(Token, Range<usize>)>, Vec<errors::OError>> {
    let mut lexer = Token::lexer(input);
    let mut tokens = Vec::default();
    let mut errors = Vec::default();
    while let Some(result) = lexer.next() {
        let span = lexer.span();
        match result {
            Ok(token) => tokens.push((token, span)),
            Err(_) => errors.push(errors::OError::new("无法识别的Token.".to_string(), span)),
        }
    }
    tokens.push((Token::EOF, input.len()..input.len()));

    if errors.is_empty() {
        Ok(tokens)
    } else {
        Err(errors)
    }
}



#[test]
fn test_lexer() {
    for r in tokenize("input = 9 <=0").unwrap() {
        println!("{:?}", r.0);
    }
}