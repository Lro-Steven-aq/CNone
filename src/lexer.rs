use std::ops::Range;

use super::errors;
use logos::Logos;

#[derive(Logos, Debug, Clone, PartialEq)]
#[logos(skip r"[ \t\r\n\f]")]
#[logos(skip r"//.*?[\n]")]
pub enum Token {
    #[token("function")]
    Function,

    #[token("if")]
    If,

    #[token("var")]
    Var,

    #[token("while")]
    While,

    #[token("else")]
    Else,

    // Types
    #[token("int")]
    Integer,

    #[token("char")]
    Char,

    #[token("float")]
    Float,

    #[token("string")]
    #[token("String")]
    StringType,

    #[token("noreturn")]
    #[token("Noreturn")]
    Noreturn,

    // Symbols
    #[token(";")]
    Semicolon, // ;

    #[token(",")]
    Comma,

    #[token(".")]
    Dot,

    #[token("(")]
    LParen, // (

    #[token(")")]
    RParen, // )

    #[token("{")]
    LBrace, // {

    #[token("}")]
    RBrace, // }

    #[token("+")]
    Plus,

    #[token("-")]
    Minus,

    #[token("*")]
    Star,

    #[token("/")]
    Slash,

    #[token("%")]
    Percent,

    #[token("=")]
    Assign,

    // Conditions
    #[token("==")]
    Eq,

    #[token("!=")]
    Neq,

    #[token("!")]
    Bang,

    #[token("&&")]
    AndAnd,

    #[token("||")]
    OrOr,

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

    #[regex(r#""(\\.|[^"\\\n])*""#, |lex| parse_string_literal(lex.slice()))]
    StringValue(String),

    #[regex(r"[a-zA-Z_][0-9a-zA-Z_]*?", |lex| {
        lex.slice().to_string()
    })]
    Identifier(String),

    #[end]
    EOF,
}

fn parse_string_literal(raw: &str) -> Option<String> {
    let inner = raw.strip_prefix('"')?.strip_suffix('"')?;
    let mut characters = inner.chars();
    let mut result = String::new();

    while let Some(character) = characters.next() {
        if character != '\\' {
            result.push(character);
            continue;
        }

        let escaped = characters.next()?;
        result.push(match escaped {
            'n' => '\n',
            'r' => '\r',
            't' => '\t',
            '0' => '\0',
            '\\' => '\\',
            '"' => '"',
            '\'' => '\'',
            _ => return None,
        });
    }

    Some(result)
}

pub fn tokenize(input: &str) -> Result<Vec<(Token, Range<usize>)>, Vec<errors::CompilerError>> {
    let mut lexer = Token::lexer(input);
    let mut tokens = Vec::default();
    let mut errors = Vec::default();
    while let Some(result) = lexer.next() {
        let span = lexer.span();
        match result {
            Ok(token) => tokens.push((token, span)),
            Err(_) => errors.push(errors::CompilerError::new("无法识别的Token.", span)),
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

#[test]
fn test_string_literal() {
    let tokens = tokenize(r#""hello\n\"x\"""#).unwrap();
    assert_eq!(tokens[0].0, Token::StringValue("hello\n\"x\"".to_string()));
}
