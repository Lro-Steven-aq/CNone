use std::ops::Range;

use logos::Span;

use crate::errors::CompilerError;
use crate::parser::expressions::{BinaryOperator, Expression, UnaryOperator};
use crate::parser::functions::Function;
use crate::parser::stmt::Statement;
use crate::parser::variables::Variable;
use crate::types::Type;

use crate::lexer::Token;

/// The result of parsing a cnone source file.
///
/// Keeping the AST separate from the parser state makes it usable by the
/// backend without having to clone or re-parse anything.
#[derive(Debug, PartialEq, Clone)]
pub struct Program {
    pub functions: Vec<Function>,
    pub globals: Vec<Variable>,
    /// Statements that are not inside a function. They are executed before
    /// `main` (or as the entry program when no `main` exists).
    pub statements: Vec<Statement>,
    pub errors: Vec<CompilerError>,
}

impl Program {
    pub fn new(
        functions: Vec<Function>,
        globals: Vec<Variable>,
        statements: Vec<Statement>,
        errors: Vec<CompilerError>,
    ) -> Self {
        Self {
            functions,
            globals,
            statements,
            errors,
        }
    }

    pub fn main(&self) -> Option<&Function> {
        self.functions
            .iter()
            .find(|function| function.name == "main")
    }
}

/// Parse a token stream produced by [`crate::lexer::tokenize`].
pub fn parse(tokens: Vec<(Token, Span)>) -> Program {
    Parser::new(tokens).parse_program()
}

struct Parser {
    tokens: Vec<(Token, Span)>,
    current: usize,
    functions: Vec<Function>,
    globals: Vec<Variable>,
    statements: Vec<Statement>,
    errors: Vec<CompilerError>,
}

impl Parser {
    fn new(tokens: Vec<(Token, Span)>) -> Self {
        Self {
            tokens,
            current: 0,
            functions: Vec::new(),
            globals: Vec::new(),
            statements: Vec::new(),
            errors: Vec::new(),
        }
    }

    fn parse_program(mut self) -> Program {
        while !self.is_eof() {
            let before = self.current;
            if self.check(&Token::Function) {
                match self.parse_function() {
                    Ok(function) => self.functions.push(function),
                    Err(error) => {
                        self.errors.push(error);
                        self.recover_to_top_level();
                    }
                }
            } else if self.check(&Token::Var) || self.is_type_start() {
                match self.parse_variable_declaration() {
                    Ok(variable) => self.globals.push(variable),
                    Err(error) => {
                        self.errors.push(error);
                        self.recover_statement();
                    }
                }
            } else {
                match self.parse_statement() {
                    Ok(statement) => self.statements.push(statement),
                    Err(error) => {
                        self.errors.push(error);
                        self.recover_statement();
                    }
                }
            }

            // Never spin on a token we could not consume.
            if self.current == before {
                self.advance();
            }
        }

        Program::new(self.functions, self.globals, self.statements, self.errors)
    }

    fn parse_function(&mut self) -> Result<Function, CompilerError> {
        self.expect(&Token::Function)?;
        let name = self.parse_identifier()?;
        self.expect(&Token::LParen)?;
        let params = self.parse_parameters()?;
        self.expect(&Token::RParen)?;

        let return_type = if self.is_return_type_start() {
            Some(self.parse_type()?)
        } else {
            None
        };

        self.expect(&Token::LBrace)?;
        let body = self.parse_statements_until_rbrace()?;
        self.expect(&Token::RBrace)?;

        Ok(Function::new(name, return_type, params, body))
    }

    fn parse_parameters(&mut self) -> Result<Vec<(Type, String)>, CompilerError> {
        let mut params = Vec::new();
        if self.check(&Token::RParen) {
            return Ok(params);
        }

        loop {
            let typ = self.parse_type()?;
            let name = self.parse_identifier()?;
            params.push((typ, name));

            if self.eat(&Token::Comma) {
                if self.check(&Token::RParen) {
                    break;
                }
                continue;
            }
            break;
        }

        Ok(params)
    }

    fn parse_variable_declaration(&mut self) -> Result<Variable, CompilerError> {
        if self.eat(&Token::Var) {
            let name = self.parse_identifier()?;
            let typ = if self.is_type_start() {
                self.parse_type()?
            } else {
                Type::INT
            };
            let init = if self.eat(&Token::Assign) {
                Some(self.parse_expression()?)
            } else {
                None
            };
            self.expect(&Token::Semicolon)?;
            return Ok(Variable::new(typ, name, init));
        }

        let typ = self.parse_type()?;
        let name = self.parse_identifier()?;
        let init = if self.eat(&Token::Assign) {
            Some(self.parse_expression()?)
        } else {
            None
        };
        self.expect(&Token::Semicolon)?;
        Ok(Variable::new(typ, name, init))
    }

    fn parse_statements_until_rbrace(&mut self) -> Result<Vec<Statement>, CompilerError> {
        let mut statements = Vec::new();
        while !self.is_eof() && !self.check(&Token::RBrace) {
            statements.push(self.parse_statement()?);
        }
        Ok(statements)
    }

    fn parse_statement(&mut self) -> Result<Statement, CompilerError> {
        if self.check(&Token::LBrace) {
            return self.parse_block();
        }
        if self.check(&Token::If) {
            return self.parse_if();
        }
        if self.check(&Token::While) {
            return self.parse_while();
        }
        if self.check(&Token::Var) || self.is_type_start() {
            return Ok(Statement::VariableDefinitions(
                self.parse_variable_declaration()?,
            ));
        }
        if self.eat(&Token::Semicolon) {
            return Ok(Statement::Block(Vec::new()));
        }

        let expression = self.parse_expression()?;
        self.expect(&Token::Semicolon)?;
        Ok(Statement::Expression(expression))
    }

    fn parse_block(&mut self) -> Result<Statement, CompilerError> {
        self.expect(&Token::LBrace)?;
        let statements = self.parse_statements_until_rbrace()?;
        self.expect(&Token::RBrace)?;
        Ok(Statement::Block(statements))
    }

    fn parse_if(&mut self) -> Result<Statement, CompilerError> {
        self.expect(&Token::If)?;
        self.expect(&Token::LParen)?;
        let condition = self.parse_expression()?;
        self.expect(&Token::RParen)?;
        let then_block = self.parse_statement_as_block()?;
        let else_block = if self.eat(&Token::Else) {
            Some(self.parse_statement_as_block()?)
        } else {
            None
        };
        Ok(Statement::If(condition, then_block, else_block))
    }

    fn parse_while(&mut self) -> Result<Statement, CompilerError> {
        self.expect(&Token::While)?;
        self.expect(&Token::LParen)?;
        let condition = self.parse_expression()?;
        self.expect(&Token::RParen)?;
        let body = self.parse_statement_as_block()?;
        Ok(Statement::While(condition, body))
    }

    fn parse_statement_as_block(&mut self) -> Result<Vec<Statement>, CompilerError> {
        match self.parse_statement()? {
            Statement::Block(block) => Ok(block),
            statement => Ok(vec![statement]),
        }
    }

    fn parse_expression(&mut self) -> Result<Expression, CompilerError> {
        self.parse_assignment()
    }

    fn parse_assignment(&mut self) -> Result<Expression, CompilerError> {
        let left = self.parse_or()?;
        if self.eat(&Token::Assign) {
            let right = self.parse_assignment()?;
            Ok(Expression::Assign(Box::new(left), Box::new(right)))
        } else {
            Ok(left)
        }
    }

    fn parse_or(&mut self) -> Result<Expression, CompilerError> {
        let mut left = self.parse_and()?;
        while self.eat(&Token::OrOr) {
            let right = self.parse_and()?;
            left = Expression::BinaryOperation(BinaryOperator::Or, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_and(&mut self) -> Result<Expression, CompilerError> {
        let mut left = self.parse_equality()?;
        while self.eat(&Token::AndAnd) {
            let right = self.parse_equality()?;
            left =
                Expression::BinaryOperation(BinaryOperator::And, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_equality(&mut self) -> Result<Expression, CompilerError> {
        let mut left = self.parse_relational()?;
        loop {
            let operator = if self.eat(&Token::Eq) {
                BinaryOperator::Eq
            } else if self.eat(&Token::Neq) {
                BinaryOperator::Ne
            } else {
                break;
            };
            let right = self.parse_relational()?;
            left = Expression::BinaryOperation(operator, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_relational(&mut self) -> Result<Expression, CompilerError> {
        let mut left = self.parse_additive()?;
        loop {
            let operator = if self.eat(&Token::Gt) {
                BinaryOperator::Gt
            } else if self.eat(&Token::Ge) {
                BinaryOperator::Ge
            } else if self.eat(&Token::Lt) {
                BinaryOperator::Lt
            } else if self.eat(&Token::Le) {
                BinaryOperator::Le
            } else {
                break;
            };
            let right = self.parse_additive()?;
            left = Expression::BinaryOperation(operator, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_additive(&mut self) -> Result<Expression, CompilerError> {
        let mut left = self.parse_multiplicative()?;
        loop {
            let operator = if self.eat(&Token::Plus) {
                BinaryOperator::Add
            } else if self.eat(&Token::Minus) {
                BinaryOperator::Sub
            } else {
                break;
            };
            let right = self.parse_multiplicative()?;
            left = Expression::BinaryOperation(operator, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_multiplicative(&mut self) -> Result<Expression, CompilerError> {
        let mut left = self.parse_unary()?;
        loop {
            let operator = if self.eat(&Token::Star) {
                BinaryOperator::Mul
            } else if self.eat(&Token::Slash) {
                BinaryOperator::Div
            } else if self.eat(&Token::Percent) {
                BinaryOperator::Mod
            } else {
                break;
            };
            let right = self.parse_unary()?;
            left = Expression::BinaryOperation(operator, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<Expression, CompilerError> {
        if self.eat(&Token::Minus) {
            let operand = self.parse_unary()?;
            return Ok(Expression::UnaryOperation(
                UnaryOperator::Neg,
                Box::new(operand),
            ));
        }
        if self.eat(&Token::Bang) {
            let operand = self.parse_unary()?;
            return Ok(Expression::UnaryOperation(
                UnaryOperator::Not,
                Box::new(operand),
            ));
        }
        if self.eat(&Token::Plus) {
            return self.parse_unary();
        }
        self.parse_primary()
    }

    fn parse_primary(&mut self) -> Result<Expression, CompilerError> {
        let token = self.peek();
        let mut expression = match token {
            Token::IntegerValue(value) => {
                let value = *value;
                self.advance();
                Expression::Integer(value)
            }
            Token::FloatValue(value) => {
                let value = *value;
                self.advance();
                Expression::Float(value)
            }
            Token::CharValue(value) => {
                let value = *value;
                self.advance();
                Expression::Char(value)
            }
            Token::StringValue(value) => {
                let value = value.clone();
                self.advance();
                Expression::String(value)
            }
            Token::Identifier(name) => {
                let name = name.clone();
                self.advance();
                if self.eat(&Token::LParen) {
                    let args = self.parse_arguments()?;
                    self.expect(&Token::RParen)?;
                    Expression::FunctionCalling(name, args)
                } else {
                    Expression::Identifier(name)
                }
            }
            Token::LParen => {
                self.advance();
                let expression = self.parse_expression()?;
                self.expect(&Token::RParen)?;
                expression
            }
            _ => {
                return Err(CompilerError::from_string(
                    format!("Expected expression, found {:?}", token),
                    self.peek_span(),
                ));
            }
        };

        while self.eat(&Token::Dot) {
            let method = self.parse_identifier()?;
            self.expect(&Token::LParen)?;
            let arguments = self.parse_arguments()?;
            self.expect(&Token::RParen)?;
            expression = Expression::MethodCalling(Box::new(expression), method, arguments);
        }

        Ok(expression)
    }

    fn parse_arguments(&mut self) -> Result<Option<Vec<Expression>>, CompilerError> {
        if self.check(&Token::RParen) {
            return Ok(None);
        }
        let mut args = Vec::new();
        loop {
            args.push(self.parse_expression()?);
            if self.eat(&Token::Comma) {
                if self.check(&Token::RParen) {
                    break;
                }
                continue;
            }
            break;
        }
        Ok(Some(args))
    }

    fn parse_identifier(&mut self) -> Result<String, CompilerError> {
        match self.peek() {
            Token::Identifier(name) => {
                let name = name.clone();
                self.advance();
                Ok(name)
            }
            token => Err(CompilerError::from_string(
                format!("Expected identifier, found {:?}", token),
                self.peek_span(),
            )),
        }
    }

    fn parse_type(&mut self) -> Result<Type, CompilerError> {
        let typ = match self.peek() {
            Token::Char => Some(Type::CHAR),
            Token::Integer => Some(Type::INT),
            Token::Float => Some(Type::FLOAT),
            Token::StringType => Some(Type::STRING),
            Token::Noreturn => Some(Type::NORETURN),
            _ => None,
        };
        match typ {
            Some(typ) => {
                self.advance();
                Ok(typ)
            }
            None => Err(CompilerError::from_string(
                "Unknown/Unsupported Type".to_string(),
                self.peek_span(),
            )),
        }
    }

    fn is_type_start(&self) -> bool {
        matches!(
            self.peek(),
            Token::Char | Token::Integer | Token::Float | Token::StringType | Token::Noreturn
        )
    }

    fn is_return_type_start(&self) -> bool {
        matches!(
            self.peek(),
            Token::Char | Token::Integer | Token::Float | Token::StringType | Token::Noreturn
        )
    }

    fn expect(&mut self, token: &Token) -> Result<(), CompilerError> {
        if self.check(token) {
            self.advance();
            Ok(())
        } else {
            Err(CompilerError::from_string(
                format!("Expected {:?}, found {:?}.", token, self.peek()),
                self.peek_span(),
            ))
        }
    }

    fn eat(&mut self, token: &Token) -> bool {
        if self.check(token) {
            self.advance();
            true
        } else {
            false
        }
    }

    fn check(&self, token: &Token) -> bool {
        self.peek() == token
    }

    fn peek(&self) -> &Token {
        self.tokens
            .get(self.current)
            .map(|(token, _)| token)
            .unwrap_or(&Token::EOF)
    }

    fn peek_span(&self) -> Range<usize> {
        self.tokens
            .get(self.current)
            .or_else(|| self.tokens.last())
            .map(|(_, span)| span.clone())
            .unwrap_or(0..0)
    }

    fn advance(&mut self) {
        if self.current < self.tokens.len() {
            self.current += 1;
        }
    }

    fn is_eof(&self) -> bool {
        matches!(self.peek(), Token::EOF)
    }

    fn recover_statement(&mut self) {
        while !self.is_eof() && !self.check(&Token::RBrace) {
            if self.eat(&Token::Semicolon) {
                return;
            }
            self.advance();
        }
    }

    fn recover_to_top_level(&mut self) {
        while !self.is_eof() && !self.check(&Token::Function) {
            self.advance();
        }
    }
}

#[cfg(test)]
mod test_ {
    use crate::lexer::tokenize;
    use crate::parser::parse;
    use crate::parser::stmt::Statement;

    #[test]
    fn parses_string_literals_and_types() {
        let source = r#"
            function main() Noreturn {
                String s = "a".concat("b");
                string t;
                print(s);
            }
        "#;
        let tokenstream = tokenize(source).expect("Lexer error");
        let prog = parse(tokenstream);
        assert!(prog.errors.is_empty(), "parse errors: {:?}", prog.errors);
        let main = &prog.functions[0];
        match &main.body[0] {
            Statement::VariableDefinitions(variable) => {
                assert_eq!(variable.typ, crate::types::Type::STRING);
                assert!(variable.init.is_some());
            }
            other => panic!("unexpected statement: {other:?}"),
        }
        match &main.body[1] {
            Statement::VariableDefinitions(variable) => {
                assert_eq!(variable.typ, crate::types::Type::STRING);
            }
            other => panic!("unexpected statement: {other:?}"),
        }
    }

    #[test]
    fn test_parser() {
        let source = r#"
            var i = 0;
            function main(int n) Noreturn {
                int a = 9;
                a = a + n;
                if (a * a > 0) {
                    print(a);
                }
                while (a > 0) {
                    a = a - 1;
                }
            }
        "#;
        let tokenstream = tokenize(source).expect("Lexer error");
        let prog = parse(tokenstream);
        assert!(prog.errors.is_empty(), "parse errors: {:?}", prog.errors);
        assert_eq!(prog.functions.len(), 1);
        assert_eq!(prog.functions[0].name, "main");
        assert_eq!(prog.globals.len(), 1);
        assert!(matches!(
            prog.functions[0].body.first(),
            Some(Statement::VariableDefinitions(_))
        ));
    }
}
