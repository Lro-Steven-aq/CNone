//! Code generation for the VM in `../vm`.
//!
//! The generator turns the cnone AST into the VM's instruction stream. The
//! instruction set and binary encoder come from the `vm_core` /
//! `vm_compiler` crates, so this file only has to deal with cnone semantics.

use std::{collections::HashMap, rc::Rc};

use vm_core::{
    constant_pool::{Constant, ConstantPool},
    instruction::Instruction,
    value::Value,
};

use crate::parser::expressions::{BinaryOperator, Expression, UnaryOperator};
use crate::parser::functions::Function;
use crate::parser::program::Program;
use crate::parser::stmt::Statement;
use crate::parser::variables::Variable;
use crate::types::Type;

const LOCAL_SEPARATOR: &str = "::";

/// A generated module, before it is turned into binary IR.  
/// The unit of a program.
pub struct GeneratedModule {
    pub instructions: Vec<Instruction>,
    pub constant_pool: ConstantPool,
}

/// The shared VM heap-slot assignment and cnone types for every variable.
#[derive(Clone, Default)]
pub struct SymbolTable {
    pub slots: HashMap<String, usize>,
    pub types: HashMap<String, Type>,
}

/// Generates VM instructions for one module (the entry program or one
/// function).
pub struct CodeGenerator {
    symbols: SymbolTable,
    function: Option<String>,

    code: Vec<Instruction>,
    pool: ConstantPool,

    labels: HashMap<String, usize>,
    jumps: Vec<(usize, String)>,
    label_counter: usize,
}

impl CodeGenerator {
    pub fn new(symbols: SymbolTable, function: Option<&str>) -> Self {
        Self {
            symbols,
            function: function.map(|name| name.to_string()),
            code: Vec::new(),
            pool: ConstantPool::new(),
            labels: HashMap::new(),
            jumps: Vec::new(),
            label_counter: 0,
        }
    }

    // ------------------------------------------------------------------
    // Symbol collection
    // ------------------------------------------------------------------

    /// Assign a heap slot to every global, parameter and local in the
    /// program. The VM keeps its heap across module boundaries, which is what
    /// makes these shared slots work for functions loaded from `lib/`.
    pub fn collect_symbols(program: &Program) -> SymbolTable {
        let mut symbols = SymbolTable::default();
        let mut next_slot = 0usize;

        for variable in &program.globals {
            Self::insert_symbol(
                &mut symbols,
                &mut next_slot,
                Self::global_key(&variable.name),
                variable.typ.clone(),
            );
        }

        for function in &program.functions {
            for (typ, parameter) in &function.params {
                Self::insert_symbol(
                    &mut symbols,
                    &mut next_slot,
                    Self::local_key(&function.name, parameter),
                    typ.clone(),
                );
            }
            for statement in &function.body {
                Self::collect_statement(
                    statement,
                    Some(&function.name),
                    &mut symbols,
                    &mut next_slot,
                );
            }
        }

        // Top-level statements share the global namespace.
        for statement in &program.statements {
            Self::collect_statement(statement, None, &mut symbols, &mut next_slot);
        }

        symbols
    }

    fn collect_statement(
        statement: &Statement,
        function: Option<&str>,
        symbols: &mut SymbolTable,
        next_slot: &mut usize,
    ) {
        match statement {
            Statement::VariableDefinitions(variable) => {
                let key = match function {
                    Some(function) => Self::local_key(function, &variable.name),
                    None => Self::global_key(&variable.name),
                };
                Self::insert_symbol(symbols, next_slot, key, variable.typ.clone());
            }
            Statement::Block(block) => {
                for statement in block {
                    Self::collect_statement(statement, function, symbols, next_slot);
                }
            }
            Statement::If(_, then_block, else_block) => {
                for statement in then_block {
                    Self::collect_statement(statement, function, symbols, next_slot);
                }
                if let Some(else_block) = else_block {
                    for statement in else_block {
                        Self::collect_statement(statement, function, symbols, next_slot);
                    }
                }
            }
            Statement::While(_, body) => {
                for statement in body {
                    Self::collect_statement(statement, function, symbols, next_slot);
                }
            }
            Statement::Expression(_) => {}
        }
    }

    fn insert_symbol(symbols: &mut SymbolTable, next_slot: &mut usize, key: String, typ: Type) {
        if !symbols.slots.contains_key(&key) {
            symbols.slots.insert(key.clone(), *next_slot);
            symbols.types.insert(key, typ);
            *next_slot += 1;
        }
    }

    fn global_key(name: &str) -> String {
        name.to_string()
    }

    fn local_key(function: &str, name: &str) -> String {
        format!("{function}{LOCAL_SEPARATOR}{name}")
    }

    // ------------------------------------------------------------------
    // Entry points used by the backend
    // ------------------------------------------------------------------

    /// Generate the entry module: globals, top-level statements and `main`.
    pub fn generate_entry(
        &mut self,
        globals: &[Variable],
        statements: &[Statement],
        main: Option<&Function>,
    ) -> Result<(), String> {
        // Reserve every variable slot before any string/object allocation.
        // Variable slots and heap objects share one address space in the VM;
        // an uninitialized slot could otherwise be handed out to `NEW`.
        self.reserve_symbol_slots()?;

        for variable in globals {
            self.emit_variable(variable)?;
        }
        for statement in statements {
            self.emit_statement(statement)?;
        }
        if let Some(main) = main {
            // `main`'s parameters and locals live in a function-local symbol
            // namespace while the preceding top-level statements use globals.
            self.function = Some(main.name.clone());
            // The entry module has no caller that could have pushed arguments,
            // so give the `main` parameters their zero values.
            for (typ, name) in &main.params {
                let slot = self.resolve_slot(name)?;
                self.push_default(typ)?;
                self.store(slot)?;
            }
            for statement in &main.body {
                self.emit_statement(statement)?;
            }
        }
        self.emit(Instruction::EXIT());
        Ok(())
    }

    /// Generate a function that can be called from another module.
    ///
    /// The caller pushes arguments from left to right; the VM stack therefore
    /// has the last argument on top. Store the parameters in reverse order.
    pub fn generate_function(&mut self, function: &Function) -> Result<(), String> {
        for (_, name) in function.params.iter().rev() {
            let slot = self.resolve_slot(name)?;
            self.store(slot)?;
        }
        for statement in &function.body {
            self.emit_statement(statement)?;
        }
        self.emit(Instruction::EXIT());
        Ok(())
    }

    /// Resolve jump targets and return the module.
    pub fn finish(mut self) -> Result<GeneratedModule, String> {
        for (index, label) in std::mem::take(&mut self.jumps) {
            let target = *self
                .labels
                .get(&label)
                .ok_or_else(|| format!("undefined code label `{label}`"))?;
            let constant = self.pool.push(Constant::Value(Value::Pointer(target)));
            match self.code.get_mut(index) {
                Some(Instruction::JUMP(operand)) | Some(Instruction::JUMPIFTRUE(operand)) => {
                    *operand = constant;
                }
                _ => {
                    return Err(format!(
                        "internal codegen error: jump patch at {index} is not a jump"
                    ));
                }
            }
        }

        Ok(GeneratedModule {
            instructions: self.code,
            constant_pool: self.pool,
        })
    }

    // ------------------------------------------------------------------
    // Statements
    // ------------------------------------------------------------------

    fn emit_statement(&mut self, statement: &Statement) -> Result<(), String> {
        match statement {
            Statement::VariableDefinitions(variable) => self.emit_variable(variable),
            Statement::Expression(expression) => self.emit_expression_statement(expression),
            Statement::Block(block) => {
                for statement in block {
                    self.emit_statement(statement)?;
                }
                Ok(())
            }
            Statement::If(condition, then_block, else_block) => {
                let else_label = self.new_label("if_else");
                let end_label = self.new_label("if_end");

                self.emit_bool_value(condition)?;
                self.jump_if_zero(&else_label);
                for statement in then_block {
                    self.emit_statement(statement)?;
                }
                self.jump(&end_label);
                self.place_label(&else_label);
                if let Some(else_block) = else_block {
                    for statement in else_block {
                        self.emit_statement(statement)?;
                    }
                }
                self.place_label(&end_label);
                Ok(())
            }
            Statement::While(condition, body) => {
                let start_label = self.new_label("while_start");
                let end_label = self.new_label("while_end");

                self.place_label(&start_label);
                self.emit_bool_value(condition)?;
                self.jump_if_zero(&end_label);
                for statement in body {
                    self.emit_statement(statement)?;
                }
                self.jump(&start_label);
                self.place_label(&end_label);
                Ok(())
            }
        }
    }

    fn emit_variable(&mut self, variable: &Variable) -> Result<(), String> {
        let slot = self.resolve_slot(&variable.name)?;
        match &variable.init {
            Some(expression) => self.emit_expr(expression)?,
            None => self.push_default(&variable.typ)?,
        }
        self.store(slot)
    }

    fn emit_expression_statement(&mut self, expression: &Expression) -> Result<(), String> {
        match expression {
            Expression::Assign(lhs, rhs) => {
                let name = match lhs.as_ref() {
                    Expression::Identifier(name) => name,
                    _ => return Err("assignment target must be an identifier".to_string()),
                };
                let slot = self.resolve_slot(name)?;
                self.emit_expr(rhs)?;
                self.store(slot)
            }
            Expression::FunctionCalling(name, args) => self.emit_call(name, args),
            expression => {
                self.emit_expr(expression)?;
                self.emit(Instruction::REMOVE());
                Ok(())
            }
        }
    }

    // ------------------------------------------------------------------
    // Expressions
    // ------------------------------------------------------------------

    fn emit_expr(&mut self, expression: &Expression) -> Result<(), String> {
        match expression {
            Expression::Integer(value) => self.push_int(*value),
            Expression::Float(value) => self.push(Value::Float(*value)),
            Expression::Char(value) => {
                let value = u8::try_from(*value as u32)
                    .map_err(|_| format!("character {value:?} is outside the VM's u8 range"))?;
                self.push(Value::Character(value))
            }
            Expression::String(value) => self.emit_string_literal(value),
            Expression::Identifier(name) => {
                let slot = self.resolve_slot(name)?;
                self.load(slot)
            }
            Expression::Expression(inner) => self.emit_expr(inner),
            Expression::BinaryOperation(operator, left, right) => match operator {
                BinaryOperator::Add => {
                    if self.is_string_expr(left) || self.is_string_expr(right) {
                        return Err(
                            "operator `+` is numeric only; use `value.concat(other)` for strings"
                                .to_string(),
                        );
                    }
                    self.emit_expr(left)?;
                    self.emit_expr(right)?;
                    self.emit(Instruction::ADD());
                    Ok(())
                }
                BinaryOperator::Mul => {
                    self.reject_string_operands(left, right, "operator `*`")?;
                    self.emit_expr(left)?;
                    self.emit_expr(right)?;
                    self.emit(Instruction::MULTIPLE());
                    Ok(())
                }
                // The VM's MINUS/DIVIDE compute `top - below` / `top / below`.
                // Push the right operand first so left stays on top.
                BinaryOperator::Sub => {
                    self.reject_string_operands(left, right, "operator `-`")?;
                    self.emit_expr(right)?;
                    self.emit_expr(left)?;
                    self.emit(Instruction::MINUS());
                    Ok(())
                }
                BinaryOperator::Div => {
                    self.reject_string_operands(left, right, "operator `/`")?;
                    self.emit_expr(right)?;
                    self.emit_expr(left)?;
                    self.emit(Instruction::DIVIDE());
                    Ok(())
                }
                BinaryOperator::Mod => Err("the target VM has no modulo instruction".to_string()),
                BinaryOperator::Eq
                | BinaryOperator::Ne
                | BinaryOperator::Gt
                | BinaryOperator::Ge
                | BinaryOperator::Lt
                | BinaryOperator::Le
                | BinaryOperator::And
                | BinaryOperator::Or => self.emit_bool_value(expression),
            },
            Expression::UnaryOperation(operator, operand) => match operator {
                UnaryOperator::Neg => {
                    if self.is_string_expr(operand) {
                        return Err("operator `-` does not support string operands".to_string());
                    }
                    self.emit_expr(operand)?;
                    self.push_int(0)?;
                    self.emit(Instruction::MINUS());
                    Ok(())
                }
                UnaryOperator::Not => self.emit_bool_value(expression),
            },
            Expression::Assign(lhs, rhs) => {
                let name = match lhs.as_ref() {
                    Expression::Identifier(name) => name,
                    _ => return Err("assignment target must be an identifier".to_string()),
                };
                let slot = self.resolve_slot(name)?;
                self.emit_expr(rhs)?;
                self.emit(Instruction::COPY());
                self.store(slot)
            }
            Expression::FunctionCalling(name, args) => {
                self.emit_call(name, args)?;
                // cnone has no return values, but an expression must leave
                // exactly one stack value behind.
                self.push_int(0)
            }
            Expression::MethodCalling(receiver, method, arguments) => {
                self.emit_method_call(receiver, method, arguments)
            }
        }
    }

    /// Emit `expression` and convert it to a 0/1 boolean.
    fn emit_bool_value(&mut self, expression: &Expression) -> Result<(), String> {
        match expression {
            Expression::BinaryOperation(BinaryOperator::And, left, right) => {
                let false_label = self.new_label("and_false");
                let end_label = self.new_label("and_end");

                self.emit_bool_value(left)?;
                self.jump_if_zero(&false_label);
                self.emit_bool_value(right)?;
                self.jump_if_zero(&false_label);
                self.push_int(1)?;
                self.jump(&end_label);
                self.place_label(&false_label);
                self.push_int(0)?;
                self.place_label(&end_label);
                Ok(())
            }
            Expression::BinaryOperation(BinaryOperator::Or, left, right) => {
                let true_label = self.new_label("or_true");
                let end_label = self.new_label("or_end");

                self.emit_bool_value(left)?;
                self.jump_if_true(&true_label);
                self.emit_bool_value(right)?;
                self.jump_if_true(&true_label);
                self.push_int(0)?;
                self.jump(&end_label);
                self.place_label(&true_label);
                self.push_int(1)?;
                self.place_label(&end_label);
                Ok(())
            }
            Expression::BinaryOperation(operator, left, right) => {
                let operator = operator.clone();
                match &operator {
                    BinaryOperator::Eq
                    | BinaryOperator::Ne
                    | BinaryOperator::Gt
                    | BinaryOperator::Ge
                    | BinaryOperator::Lt
                    | BinaryOperator::Le => {
                        if self.is_string_expr(left) || self.is_string_expr(right) {
                            return Err("string comparison is not supported".to_string());
                        }
                        // `CMP` yields -1/0/1 for top ? below. Pushing the
                        // right operand first makes the result describe
                        // `left ? right`.
                        self.emit_expr(right)?;
                        self.emit_expr(left)?;
                        self.emit(Instruction::CMP());
                        self.emit_relation_flag(&operator)?;
                        Ok(())
                    }
                    _ => {
                        // Add/Sub/Mul/Div/Mod, which are valid expressions but
                        // not booleans; normalize their truthiness.
                        self.emit_expr(expression)?;
                        self.normalize_truthiness()
                    }
                }
            }
            Expression::UnaryOperation(UnaryOperator::Not, operand) => {
                let true_label = self.new_label("not_true");
                let end_label = self.new_label("not_end");
                self.emit_bool_value(operand)?;
                self.jump_if_true(&true_label);
                self.push_int(1)?;
                self.jump(&end_label);
                self.place_label(&true_label);
                self.push_int(0)?;
                self.place_label(&end_label);
                Ok(())
            }
            expression => {
                self.emit_expr(expression)?;
                self.normalize_truthiness()
            }
        }
    }

    /// Convert a raw `CMP` result on the stack into a 0/1 boolean.
    fn emit_relation_flag(&mut self, operator: &BinaryOperator) -> Result<(), String> {
        match operator {
            BinaryOperator::Eq => self.materialize_flag(true),
            BinaryOperator::Ne => self.materialize_flag(false),
            BinaryOperator::Lt => {
                self.push_int(-1)?;
                self.emit(Instruction::CMP());
                self.materialize_flag(true)
            }
            BinaryOperator::Gt => {
                self.push_int(1)?;
                self.emit(Instruction::CMP());
                self.materialize_flag(true)
            }
            BinaryOperator::Le => {
                self.push_int(1)?;
                self.emit(Instruction::CMP());
                self.materialize_flag(false)
            }
            BinaryOperator::Ge => {
                self.push_int(-1)?;
                self.emit(Instruction::CMP());
                self.materialize_flag(false)
            }
            _ => Err(format!("`{operator:?}` is not a relation")),
        }
    }

    /// The stack holds a flag `x`; replace it with a 0/1 boolean. If
    /// `true_if_zero` the boolean is true exactly when `x == 0`.
    fn materialize_flag(&mut self, true_if_zero: bool) -> Result<(), String> {
        let target_label = self.new_label("bool_target");
        let end_label = self.new_label("bool_end");

        if true_if_zero {
            // Non-zero falls through to the false value.
            let false_label = self.new_label("bool_false");
            self.jump_if_true(&false_label);
            self.push_int(1)?;
            self.jump(&end_label);
            self.place_label(&false_label);
            self.push_int(0)?;
            self.place_label(&end_label);
        } else {
            self.jump_if_true(&target_label);
            self.push_int(0)?;
            self.jump(&end_label);
            self.place_label(&target_label);
            self.push_int(1)?;
            self.place_label(&end_label);
        }
        Ok(())
    }

    fn normalize_truthiness(&mut self) -> Result<(), String> {
        let true_label = self.new_label("truthy");
        let end_label = self.new_label("truthy_end");
        self.jump_if_true(&true_label);
        self.push_int(0)?;
        self.jump(&end_label);
        self.place_label(&true_label);
        self.push_int(1)?;
        self.place_label(&end_label);
        Ok(())
    }

    fn emit_call(&mut self, name: &str, arguments: &Option<Vec<Expression>>) -> Result<(), String> {
        if let Some(arguments) = arguments {
            for argument in arguments {
                self.emit_expr(argument)?;
            }
        }
        let index = self.pool.push(Constant::from_str(name));
        self.emit(Instruction::CALL(index));
        if name == "print" {
            self.emit_newline()?;
        }
        Ok(())
    }

    /// cnone's `print` is the VM's `print` followed by `newline`.
    ///
    /// `../vm/lib/newline.vmasm` is itself just `push 10; call printch`. Inline
    /// that sequence so generated IR does not need an extra library module.
    fn emit_newline(&mut self) -> Result<(), String> {
        self.push_int(10)?;
        let index = self.pool.push(Constant::from_str("printch"));
        self.emit(Instruction::CALL(index));
        Ok(())
    }

    /// A cnone string literal is a `string` heap object. `NEW` pushes its
    /// pointer onto the stack. Passing the content as a single type argument
    /// preserves spaces and other characters exactly.
    fn emit_string_literal(&mut self, content: &str) -> Result<(), String> {
        let type_index = self.pool.push(Constant::from_str("string"));
        let args_index = self
            .pool
            .push(Constant::from_vec_strings(vec![Rc::<str>::from(content)]));
        self.emit(Instruction::NEW(type_index, args_index));
        Ok(())
    }

    /// Emit `receiver.concat(argument)` for two strings.
    ///
    /// The VM's `std/string/concat` appends the string below the top pointer
    /// into the string on top, then consumes both. Keep an extra copy of the
    /// receiver pointer below the operands: after `receiver`, `copy`,
    /// `argument`, `swap` the stack is `[receiver, argument, receiver]`; the
    /// call consumes the top two and leaves the concatenated receiver pointer
    /// behind.
    fn emit_string_concat(&mut self, left: &Expression, right: &Expression) -> Result<(), String> {
        self.emit_expr(left)?;
        self.emit(Instruction::COPY());
        self.emit_expr(right)?;
        self.emit(Instruction::SWAP());
        let index = self.pool.push(Constant::from_str("std/string/concat"));
        self.emit(Instruction::CALL(index));
        Ok(())
    }

    fn emit_method_call(
        &mut self,
        receiver: &Expression,
        method: &str,
        arguments: &Option<Vec<Expression>>,
    ) -> Result<(), String> {
        match method {
            "concat" => {
                let arguments = arguments.as_deref().unwrap_or(&[]);
                if arguments.len() != 1 {
                    return Err("`concat` expects exactly one argument".to_string());
                }
                if !self.is_string_expr(receiver) {
                    return Err("`concat` can only be called on a string".to_string());
                }
                if !self.is_string_expr(&arguments[0]) {
                    return Err("`concat` expects a string argument".to_string());
                }
                self.emit_string_concat(receiver, &arguments[0])
            }
            _ => Err(format!("unknown method `{method}`")),
        }
    }

    fn is_string_expr(&self, expression: &Expression) -> bool {
        self.expr_type(expression) == Some(Type::STRING)
    }

    fn reject_string_operands(
        &self,
        left: &Expression,
        right: &Expression,
        operator: &str,
    ) -> Result<(), String> {
        if self.is_string_expr(left) || self.is_string_expr(right) {
            return Err(format!("{operator} does not support string operands"));
        }
        Ok(())
    }

    /// Best-effort expression type inference used to choose string
    /// operations. Returns `None` when the type is not statically known.
    fn expr_type(&self, expression: &Expression) -> Option<Type> {
        match expression {
            Expression::Integer(_) => Some(Type::INT),
            Expression::Float(_) => Some(Type::FLOAT),
            Expression::Char(_) => Some(Type::CHAR),
            Expression::String(_) => Some(Type::STRING),
            Expression::Identifier(name) => self.resolve_type(name),
            Expression::Expression(inner) => self.expr_type(inner),
            Expression::BinaryOperation(operator, left, right) => match operator {
                BinaryOperator::And
                | BinaryOperator::Or
                | BinaryOperator::Eq
                | BinaryOperator::Ne
                | BinaryOperator::Gt
                | BinaryOperator::Ge
                | BinaryOperator::Lt
                | BinaryOperator::Le => Some(Type::INT),
                BinaryOperator::Add => {
                    let left_type = self.expr_type(left);
                    let right_type = self.expr_type(right);
                    Self::numeric_result(left_type, right_type)
                }
                BinaryOperator::Sub
                | BinaryOperator::Mul
                | BinaryOperator::Div
                | BinaryOperator::Mod => {
                    let left_type = self.expr_type(left);
                    let right_type = self.expr_type(right);
                    if left_type == Some(Type::STRING) || right_type == Some(Type::STRING) {
                        None
                    } else {
                        Self::numeric_result(left_type, right_type)
                    }
                }
            },
            Expression::UnaryOperation(operator, operand) => match operator {
                UnaryOperator::Neg => self.expr_type(operand),
                UnaryOperator::Not => Some(Type::INT),
            },
            Expression::Assign(_, right) => self.expr_type(right),
            Expression::FunctionCalling(_, _) => None,
            Expression::MethodCalling(receiver, method, arguments) => match method.as_str() {
                "concat" => {
                    let arguments = arguments.as_ref();
                    if self.is_string_expr(receiver)
                        && arguments.is_some_and(|arguments| {
                            arguments.len() == 1 && self.is_string_expr(&arguments[0])
                        })
                    {
                        Some(Type::STRING)
                    } else {
                        None
                    }
                }
                _ => None,
            },
        }
    }

    fn numeric_result(left: Option<Type>, right: Option<Type>) -> Option<Type> {
        match (left, right) {
            (Some(Type::STRING), _) | (_, Some(Type::STRING)) => None,
            (Some(Type::FLOAT), _) | (_, Some(Type::FLOAT)) => Some(Type::FLOAT),
            (Some(_), Some(_)) => Some(Type::INT),
            _ => None,
        }
    }

    fn resolve_type(&self, name: &str) -> Option<Type> {
        if let Some(function) = &self.function {
            let key = Self::local_key(function, name);
            if let Some(typ) = self.symbols.types.get(&key) {
                return Some(typ.clone());
            }
        }
        self.symbols.types.get(&Self::global_key(name)).cloned()
    }

    // ------------------------------------------------------------------
    // Small helpers
    // ------------------------------------------------------------------

    /// Write a dummy value into every variable slot so the VM's heap
    /// allocator (used by `NEW`) will not hand those indices out to objects.
    fn reserve_symbol_slots(&mut self) -> Result<(), String> {
        let mut slots = self.symbols.slots.values().copied().collect::<Vec<_>>();
        slots.sort_unstable();
        slots.dedup();
        for slot in slots {
            self.push_int(0)?;
            self.store(slot)?;
        }
        Ok(())
    }

    fn resolve_slot(&self, name: &str) -> Result<usize, String> {
        if let Some(function) = &self.function {
            let key = Self::local_key(function, name);
            if let Some(slot) = self.symbols.slots.get(&key) {
                return Ok(*slot);
            }
        }
        self.symbols
            .slots
            .get(&Self::global_key(name))
            .copied()
            .ok_or_else(|| format!("undefined variable `{name}`"))
    }

    fn push_default(&mut self, typ: &Type) -> Result<(), String> {
        match typ {
            Type::INT | Type::NORETURN => self.push_int(0),
            Type::FLOAT => self.push(Value::Float(0.0)),
            Type::CHAR => self.push(Value::Character(0)),
            Type::STRING => self.emit_string_literal(""),
        }
    }

    fn push_int(&mut self, value: i64) -> Result<(), String> {
        let value = i32::try_from(value)
            .map_err(|_| format!("integer {value} does not fit into the VM's i32"))?;
        self.push(Value::Integer(value))
    }

    fn push(&mut self, value: Value) -> Result<(), String> {
        let index = self.pool.push(Constant::Value(value));
        self.emit(Instruction::PUSH(index));
        Ok(())
    }

    fn load(&mut self, slot: usize) -> Result<(), String> {
        let index = self.slot_constant(slot)?;
        self.emit(Instruction::LOAD(index));
        Ok(())
    }

    fn store(&mut self, slot: usize) -> Result<(), String> {
        let index = self.slot_constant(slot)?;
        self.emit(Instruction::STORE(index));
        Ok(())
    }

    fn slot_constant(&mut self, slot: usize) -> Result<u32, String> {
        let slot = i32::try_from(slot)
            .map_err(|_| format!("heap slot {slot} does not fit into the VM's i32"))?;
        Ok(self.pool.push(Constant::Value(Value::Integer(slot))))
    }

    fn emit(&mut self, instruction: Instruction) {
        self.code.push(instruction);
    }

    fn new_label(&mut self, prefix: &str) -> String {
        let label = format!("{prefix}_{}", self.label_counter);
        self.label_counter += 1;
        label
    }

    fn place_label(&mut self, label: &str) {
        self.labels.insert(label.to_string(), self.code.len());
    }

    fn jump(&mut self, label: &str) {
        let index = self.code.len();
        self.jumps.push((index, label.to_string()));
        self.emit(Instruction::JUMP(0));
    }

    fn jump_if_true(&mut self, label: &str) {
        let index = self.code.len();
        self.jumps.push((index, label.to_string()));
        self.emit(Instruction::JUMPIFTRUE(0));
    }

    /// Jump to `label` when the value on top of the stack is zero.
    fn jump_if_zero(&mut self, label: &str) {
        let nonzero_label = self.new_label("nonzero");
        self.jump_if_true(&nonzero_label);
        self.jump(label);
        self.place_label(&nonzero_label);
    }
}
