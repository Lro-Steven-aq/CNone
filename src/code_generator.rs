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

const SCRATCH_SLOTS: usize = 64;
const GLOBAL_SCOPE: &str = "g";
const FUNCTION_SCOPE_PREFIX: &str = "f/";
const LOCAL_SEPARATOR: &str = "::";

/// A generated module, before it is turned into binary IR.
pub struct GeneratedModule {
    pub instructions: Vec<Instruction>,
    pub constant_pool: ConstantPool,
}

/// The shared VM heap-slot assignment and cnone types for every variable.
#[derive(Clone, Default)]
pub struct SymbolTable {
    pub slots: HashMap<String, usize>,
    pub types: HashMap<String, Type>,
    /// Parameter types of user-defined functions (used for call checking).
    pub functions: HashMap<String, Vec<Type>>,
}

/// One lexical scope while generating code.
#[derive(Clone)]
struct ScopeFrame {
    bindings: HashMap<String, (usize, Type)>,
    /// String-valued variables that must be released when this scope ends.
    release_slots: Vec<usize>,
}

/// Generates VM instructions for one module (the entry program or one
/// function).
pub struct CodeGenerator {
    symbols: SymbolTable,
    scopes: Vec<ScopeFrame>,
    available_scratch: Vec<usize>,
    scratch_base: usize,

    code: Vec<Instruction>,
    pool: ConstantPool,

    labels: HashMap<String, usize>,
    jumps: Vec<(usize, String)>,
    label_counter: usize,
}

impl CodeGenerator {
    pub fn new(symbols: SymbolTable) -> Self {
        let scratch_base = symbols
            .slots
            .values()
            .copied()
            .max()
            .map(|slot| slot + 1)
            .unwrap_or(0);
        let available_scratch = (scratch_base..scratch_base + SCRATCH_SLOTS).collect();
        Self {
            symbols,
            scopes: Vec::new(),
            available_scratch,
            scratch_base,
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
        let global_scope = Self::global_scope_path();

        for variable in &program.globals {
            Self::insert_symbol(
                &mut symbols,
                &mut next_slot,
                Self::declaration_key(&global_scope, &variable.name),
                variable.typ.clone(),
            );
        }

        for function in &program.functions {
            let scope = Self::function_scope_path(&function.name);
            for (typ, parameter) in &function.params {
                Self::insert_symbol(
                    &mut symbols,
                    &mut next_slot,
                    Self::declaration_key(&scope, parameter),
                    typ.clone(),
                );
            }
            Self::collect_statements(&function.body, &scope, &mut symbols, &mut next_slot);
            symbols.functions.insert(
                function.name.clone(),
                function.params.iter().map(|(typ, _)| typ.clone()).collect(),
            );
        }

        Self::collect_statements(
            &program.statements,
            &global_scope,
            &mut symbols,
            &mut next_slot,
        );

        symbols
    }

    fn collect_statements(
        statements: &[Statement],
        scope_path: &str,
        symbols: &mut SymbolTable,
        next_slot: &mut usize,
    ) {
        for (index, statement) in statements.iter().enumerate() {
            match statement {
                Statement::VariableDefinitions(variable) => {
                    Self::insert_symbol(
                        symbols,
                        next_slot,
                        Self::declaration_key(scope_path, &variable.name),
                        variable.typ.clone(),
                    );
                }
                Statement::Block(block) => {
                    Self::collect_statements(
                        block,
                        &Self::block_scope_path(scope_path, index),
                        symbols,
                        next_slot,
                    );
                }
                Statement::If(_, then_block, else_block) => {
                    Self::collect_statements(
                        then_block,
                        &Self::if_then_scope_path(scope_path, index),
                        symbols,
                        next_slot,
                    );
                    if let Some(else_block) = else_block {
                        Self::collect_statements(
                            else_block,
                            &Self::if_else_scope_path(scope_path, index),
                            symbols,
                            next_slot,
                        );
                    }
                }
                Statement::While(_, body) => {
                    Self::collect_statements(
                        body,
                        &Self::while_body_scope_path(scope_path, index),
                        symbols,
                        next_slot,
                    );
                }
                Statement::Expression(_) => {}
            }
        }
    }

    fn insert_symbol(symbols: &mut SymbolTable, next_slot: &mut usize, key: String, typ: Type) {
        if !symbols.slots.contains_key(&key) {
            symbols.slots.insert(key.clone(), *next_slot);
            symbols.types.insert(key, typ);
            *next_slot += 1;
        }
    }

    fn global_scope_path() -> String {
        GLOBAL_SCOPE.to_string()
    }

    fn function_scope_path(name: &str) -> String {
        format!("{FUNCTION_SCOPE_PREFIX}{name}")
    }

    fn block_scope_path(scope_path: &str, index: usize) -> String {
        format!("{scope_path}/{index}")
    }

    fn if_then_scope_path(scope_path: &str, index: usize) -> String {
        format!("{scope_path}/{index}.then")
    }

    fn if_else_scope_path(scope_path: &str, index: usize) -> String {
        format!("{scope_path}/{index}.else")
    }

    fn while_body_scope_path(scope_path: &str, index: usize) -> String {
        format!("{scope_path}/{index}.body")
    }

    fn declaration_key(scope_path: &str, name: &str) -> String {
        format!("{scope_path}{LOCAL_SEPARATOR}{name}")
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
        // Reserve every variable and scratch slot before any string/object
        // allocation. Variable slots and heap objects share one address space
        // in the VM; an uninitialized slot could otherwise be handed out to
        // `NEW`.
        self.reserve_symbol_slots()?;

        self.push_global_scope(true)?;
        self.initialize_global_strings()?;
        for variable in globals {
            self.emit_global_variable(variable)?;
        }
        self.emit_scope_statements(statements, &Self::global_scope_path())?;

        if let Some(main) = main {
            self.push_function_scope(main)?;
            // The entry module has no caller that could have pushed arguments,
            // so give the `main` parameters their zero values.
            for (typ, name) in &main.params {
                let (slot, _) = self
                    .resolve_binding(name)
                    .ok_or_else(|| format!("undefined parameter `{name}`"))?;
                self.push_default(typ)?;
                self.store(slot)?;
            }
            let scope = Self::function_scope_path(&main.name);
            self.emit_scope_statements(&main.body, &scope)?;
            self.release_current_scope()?;
        }

        self.release_current_scope()?;
        self.emit(Instruction::EXIT());
        Ok(())
    }

    /// Generate a function that can be called from another module.
    ///
    /// The caller pushes arguments from left to right; the VM stack therefore
    /// has the last argument on top. Store the parameters in reverse order.
    pub fn generate_function(&mut self, function: &Function) -> Result<(), String> {
        self.push_global_scope(false)?;
        self.push_function_scope(function)?;

        for (_, name) in function.params.iter().rev() {
            let (slot, _) = self
                .resolve_binding(name)
                .ok_or_else(|| format!("undefined parameter `{name}`"))?;
            self.store(slot)?;
        }

        let scope = Self::function_scope_path(&function.name);
        self.emit_scope_statements(&function.body, &scope)?;

        self.release_current_scope()?;
        self.release_current_scope()?;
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
    // Lexical scopes
    // ------------------------------------------------------------------

    fn push_scope(&mut self) {
        self.scopes.push(ScopeFrame {
            bindings: HashMap::new(),
            release_slots: Vec::new(),
        });
    }

    fn push_global_scope(&mut self, release: bool) -> Result<(), String> {
        let path = Self::global_scope_path();
        let prefix = format!("{path}{LOCAL_SEPARATOR}");
        let mut entries = Vec::new();

        for (key, slot) in &self.symbols.slots {
            if let Some(name) = key.strip_prefix(&prefix) {
                if let Some(typ) = self.symbols.types.get(key) {
                    entries.push((*slot, name.to_string(), typ.clone()));
                }
            }
        }
        entries.sort_by_key(|(slot, _, _)| *slot);

        self.push_scope();
        for (slot, name, typ) in entries {
            let frame = self
                .scopes
                .last_mut()
                .ok_or_else(|| "scope stack underflow".to_string())?;
            frame.bindings.insert(name, (slot, typ.clone()));
            if release && typ == Type::STRING {
                frame.release_slots.push(slot);
            }
        }
        Ok(())
    }

    fn push_function_scope(&mut self, function: &Function) -> Result<(), String> {
        let scope = Self::function_scope_path(&function.name);
        self.push_scope();
        for (typ, name) in &function.params {
            let (slot, _) = self.lookup_declaration(&scope, name)?;
            self.bind_current(name, slot, typ.clone())?;
        }
        Ok(())
    }

    fn bind_current(&mut self, name: &str, slot: usize, typ: Type) -> Result<(), String> {
        let frame = self
            .scopes
            .last_mut()
            .ok_or_else(|| "scope stack underflow".to_string())?;
        if frame.bindings.contains_key(name) {
            return Err(format!("duplicate variable `{name}` in the current scope"));
        }
        frame.bindings.insert(name.to_string(), (slot, typ.clone()));
        if typ == Type::STRING {
            frame.release_slots.push(slot);
        }
        Ok(())
    }

    fn resolve_binding(&self, name: &str) -> Option<(usize, Type)> {
        for frame in self.scopes.iter().rev() {
            if let Some(binding) = frame.bindings.get(name) {
                return Some(binding.clone());
            }
        }
        None
    }

    fn resolve_type(&self, name: &str) -> Option<Type> {
        self.resolve_binding(name).map(|(_, typ)| typ)
    }

    fn lookup_declaration(&self, scope_path: &str, name: &str) -> Result<(usize, Type), String> {
        let key = Self::declaration_key(scope_path, name);
        let slot = self
            .symbols
            .slots
            .get(&key)
            .copied()
            .ok_or_else(|| format!("unknown declaration `{key}`"))?;
        let typ = self
            .symbols
            .types
            .get(&key)
            .cloned()
            .ok_or_else(|| format!("missing type for declaration `{key}`"))?;
        Ok((slot, typ))
    }

    fn release_current_scope(&mut self) -> Result<(), String> {
        let frame = self
            .scopes
            .pop()
            .ok_or_else(|| "scope stack underflow".to_string())?;
        for slot in frame.release_slots.into_iter().rev() {
            self.release_slot_value(slot)?;
        }
        Ok(())
    }

    // ------------------------------------------------------------------
    // Statements
    // ------------------------------------------------------------------

    fn emit_scope_statements(
        &mut self,
        statements: &[Statement],
        scope_path: &str,
    ) -> Result<(), String> {
        for (index, statement) in statements.iter().enumerate() {
            self.emit_statement(statement, scope_path, index)?;
        }
        Ok(())
    }

    fn emit_statement(
        &mut self,
        statement: &Statement,
        scope_path: &str,
        index: usize,
    ) -> Result<(), String> {
        match statement {
            Statement::VariableDefinitions(variable) => self.emit_variable(variable, scope_path),
            Statement::Expression(expression) => self.emit_expression_statement(expression),
            Statement::Block(block) => {
                let child_scope = Self::block_scope_path(scope_path, index);
                self.push_scope();
                self.emit_scope_statements(block, &child_scope)?;
                self.release_current_scope()
            }
            Statement::If(condition, then_block, else_block) => {
                let else_label = self.new_label("if_else");
                let end_label = self.new_label("if_end");

                self.emit_bool_value(condition)?;
                self.jump_if_zero(&else_label);

                let then_scope = Self::if_then_scope_path(scope_path, index);
                self.push_scope();
                self.emit_scope_statements(then_block, &then_scope)?;
                self.release_current_scope()?;
                self.jump(&end_label);

                self.place_label(&else_label);
                if let Some(else_block) = else_block {
                    let else_scope = Self::if_else_scope_path(scope_path, index);
                    self.push_scope();
                    self.emit_scope_statements(else_block, &else_scope)?;
                    self.release_current_scope()?;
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

                let body_scope = Self::while_body_scope_path(scope_path, index);
                self.push_scope();
                self.emit_scope_statements(body, &body_scope)?;
                self.release_current_scope()?;
                self.jump(&start_label);
                self.place_label(&end_label);
                Ok(())
            }
        }
    }

    fn emit_variable(&mut self, variable: &Variable, scope_path: &str) -> Result<(), String> {
        if self
            .scopes
            .last()
            .is_some_and(|frame| frame.bindings.contains_key(&variable.name))
        {
            return Err(format!(
                "duplicate variable `{}` in the current scope",
                variable.name
            ));
        }

        let (slot, typ) = self.lookup_declaration(scope_path, &variable.name)?;
        if let Some(initializer) = &variable.init {
            let init_type = self.expr_type(initializer);
            self.check_value_type(&typ, init_type, "variable declaration")?;
        }

        self.emit_variable_initializer(variable, slot, &typ)?;
        self.bind_current(&variable.name, slot, typ)
    }

    fn emit_global_variable(&mut self, variable: &Variable) -> Result<(), String> {
        let scope = Self::global_scope_path();
        let (slot, typ) = self.lookup_declaration(&scope, &variable.name)?;
        if let Some(initializer) = &variable.init {
            let init_type = self.expr_type(initializer);
            self.check_value_type(&typ, init_type, "global variable declaration")?;
        }

        match &variable.init {
            Some(initializer) => self.emit_expr(initializer)?,
            None => self.push_default(&typ)?,
        }
        if typ == Type::STRING {
            self.release_slot_value(slot)?;
        }
        self.store(slot)
    }

    fn emit_variable_initializer(
        &mut self,
        variable: &Variable,
        slot: usize,
        typ: &Type,
    ) -> Result<(), String> {
        match &variable.init {
            Some(initializer) => self.emit_expr(initializer)?,
            None => self.push_default(typ)?,
        }
        self.store(slot)
    }

    fn initialize_global_strings(&mut self) -> Result<(), String> {
        let prefix = format!("{}::", Self::global_scope_path());
        let mut slots = self
            .symbols
            .slots
            .iter()
            .filter_map(|(key, slot)| {
                if key.starts_with(&prefix) && self.symbols.types.get(key) == Some(&Type::STRING) {
                    Some(*slot)
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        slots.sort_unstable();
        for slot in slots {
            self.push_default(&Type::STRING)?;
            self.store(slot)?;
        }
        Ok(())
    }

    fn emit_expression_statement(&mut self, expression: &Expression) -> Result<(), String> {
        match expression {
            Expression::Assign(lhs, rhs) => self.emit_assignment_statement(lhs, rhs),
            Expression::FunctionCalling(name, args) => self.emit_call(name, args),
            expression => {
                let typ = self.expr_type(expression);
                self.emit_expr(expression)?;
                if typ == Some(Type::STRING) {
                    self.emit_release()
                } else {
                    self.emit(Instruction::REMOVE());
                    Ok(())
                }
            }
        }
    }

    fn emit_assignment_statement(
        &mut self,
        lhs: &Expression,
        rhs: &Expression,
    ) -> Result<(), String> {
        let name = Self::assignment_target_name(lhs)?;
        let (slot, typ) = self
            .resolve_binding(name)
            .ok_or_else(|| format!("undefined variable `{name}`"))?;
        let rhs_type = self.expr_type(rhs);
        self.check_value_type(&typ, rhs_type, "assignment")?;

        self.emit_expr(rhs)?;
        if typ == Type::STRING {
            self.release_slot_value(slot)?;
        }
        self.store(slot)
    }

    fn assignment_target_name(lhs: &Expression) -> Result<&str, String> {
        match lhs {
            Expression::Identifier(name) => Ok(name),
            _ => Err("assignment target must be an identifier".to_string()),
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
                let (slot, typ) = self
                    .resolve_binding(name)
                    .ok_or_else(|| format!("undefined variable `{name}`"))?;
                self.load(slot)?;
                if typ == Type::STRING {
                    self.emit_retain()?;
                }
                Ok(())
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
            Expression::Assign(lhs, rhs) => self.emit_assignment_expression(lhs, rhs),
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

    fn emit_assignment_expression(
        &mut self,
        lhs: &Expression,
        rhs: &Expression,
    ) -> Result<(), String> {
        let name = Self::assignment_target_name(lhs)?;
        let (slot, typ) = self
            .resolve_binding(name)
            .ok_or_else(|| format!("undefined variable `{name}`"))?;
        let rhs_type = self.expr_type(rhs);
        self.check_value_type(&typ, rhs_type, "assignment")?;

        self.emit_expr(rhs)?;
        if typ == Type::STRING {
            self.release_slot_value(slot)?;
            self.store(slot)?;
            self.load(slot)?;
            self.emit_retain()
        } else {
            self.emit(Instruction::COPY());
            self.store(slot)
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
                        self.emit_expr(right)?;
                        self.emit_expr(left)?;
                        self.emit(Instruction::CMP());
                        self.emit_relation_flag(&operator)?;
                        Ok(())
                    }
                    _ => {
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
                if self.is_string_expr(expression) {
                    self.emit_expr(expression)?;
                    self.emit_release()?;
                    self.push_int(1)
                } else {
                    self.emit_expr(expression)?;
                    self.normalize_truthiness()
                }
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
        let is_print = name == "print";
        if is_print {
            let argument_count = arguments.as_ref().map_or(0, Vec::len);
            if argument_count != 1 {
                return Err(format!(
                    "`print` expects exactly one argument, found {argument_count}"
                ));
            }
        }
        if !is_print {
            if let Some(params) = self.symbols.functions.get(name).cloned() {
                return self.emit_user_call(name, &params, arguments);
            }
        }

        // VM builtin: the VM consumes argument pointers without releasing
        // them, so keep one reference per string argument and release it
        // after the call.
        let mut saved = Vec::new();
        if let Some(arguments) = arguments {
            for argument in arguments {
                let is_string = self.is_string_expr(argument);
                self.emit_expr(argument)?;
                if is_string {
                    let scratch = self.allocate_scratch()?;
                    self.emit(Instruction::COPY());
                    self.store(scratch)?;
                    saved.push(scratch);
                }
            }
        }
        let index = self.pool.push(Constant::from_str(name));
        self.emit(Instruction::CALL(index));
        for scratch in saved {
            self.load(scratch)?;
            self.emit_release()?;
            self.free_scratch(scratch);
        }
        if is_print {
            self.emit_newline()?;
        }
        Ok(())
    }

    fn emit_user_call(
        &mut self,
        name: &str,
        params: &[Type],
        arguments: &Option<Vec<Expression>>,
    ) -> Result<(), String> {
        let arguments = arguments.as_deref().unwrap_or(&[]);
        if arguments.len() != params.len() {
            return Err(format!(
                "function `{name}` expects {} argument(s), found {}",
                params.len(),
                arguments.len()
            ));
        }
        for (argument, param) in arguments.iter().zip(params.iter()) {
            let arg_type = self.expr_type(argument);
            self.check_value_type(param, arg_type, "function argument")?;
        }
        for argument in arguments {
            self.emit_expr(argument)?;
        }
        let index = self.pool.push(Constant::from_str(name));
        self.emit(Instruction::CALL(index));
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

                self.emit_expr(receiver)?;
                let scratch = self.allocate_scratch()?;
                self.emit(Instruction::COPY());
                self.store(scratch)?;

                self.emit_expr(&arguments[0])?;
                self.emit(Instruction::COPY());
                self.load(scratch)?;

                let index = self.pool.push(Constant::from_str("std/string/concat"));
                self.emit(Instruction::CALL(index));
                // concat consumes the argument pointer; drop its reference.
                self.emit_release()?;
                self.free_scratch(scratch);
                Ok(())
            }
            _ => Err(format!("unknown method `{method}`")),
        }
    }

    // ------------------------------------------------------------------
    // Strings and reference counting
    // ------------------------------------------------------------------

    /// A cnone string literal is a `string` heap object. `NEW` pushes its
    /// pointer onto the stack. The following VM heap slot is reserved as the
    /// object's reference count (initialized to 1).
    fn emit_string_literal(&mut self, content: &str) -> Result<(), String> {
        let type_index = self.pool.push(Constant::from_str("string"));
        let args_index = self
            .pool
            .push(Constant::from_vec_strings(vec![Rc::<str>::from(content)]));
        self.emit(Instruction::NEW(type_index, args_index));

        // [pointer] -> [pointer, pointer + 1, 1] -> [pointer]
        self.emit(Instruction::COPY());
        self.push_int(1)?;
        self.emit(Instruction::ADD());
        self.push_int(1)?;
        self.emit(Instruction::STOREI());
        Ok(())
    }

    /// Increment the string reference count at `[pointer + 1]` while leaving
    /// the pointer on the stack.
    fn emit_retain(&mut self) -> Result<(), String> {
        let scratch = self.allocate_scratch()?;
        self.emit(Instruction::COPY());
        self.store(scratch)?;
        self.push_int(1)?;
        self.emit(Instruction::ADD());
        self.emit(Instruction::LOADI());
        self.push_int(1)?;
        self.emit(Instruction::ADD());
        self.load(scratch)?;
        self.push_int(1)?;
        self.emit(Instruction::ADD());
        self.emit(Instruction::SWAP());
        self.emit(Instruction::STOREI());
        self.load(scratch)?;
        self.free_scratch(scratch);
        Ok(())
    }

    /// Decrement the reference count for the pointer on top of the stack. If
    /// it reaches zero, release both the object slot and its refcount slot.
    fn emit_release(&mut self) -> Result<(), String> {
        let scratch = self.allocate_scratch()?;
        self.emit(Instruction::COPY());
        self.store(scratch)?;
        self.push_int(1)?;
        self.emit(Instruction::ADD());
        self.emit(Instruction::LOADI());
        self.push_int(1)?;
        self.emit(Instruction::SWAP());
        self.emit(Instruction::MINUS());
        self.load(scratch)?;
        self.push_int(1)?;
        self.emit(Instruction::ADD());
        self.emit(Instruction::SWAP());
        self.emit(Instruction::STOREI());

        self.load(scratch)?;
        self.push_int(1)?;
        self.emit(Instruction::ADD());
        self.emit(Instruction::LOADI());

        let end_label = self.new_label("release_end");
        self.jump_if_true(&end_label);

        // Reference count is zero: free only the object slot. The paired
        // refcount slot stays permanently occupied: freeing it would leave a
        // `Freed` entry that our next `STORE` at `pointer + 1` cannot use.
        self.load(scratch)?;
        self.emit(Instruction::FREEI());

        self.place_label(&end_label);
        self.free_scratch(scratch);
        Ok(())
    }

    fn release_slot_value(&mut self, slot: usize) -> Result<(), String> {
        self.load(slot)?;
        self.emit_release()?;
        self.push_int(0)?;
        self.store(slot)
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

    fn check_value_type(
        &self,
        expected: &Type,
        found: Option<Type>,
        context: &str,
    ) -> Result<(), String> {
        if *expected == Type::STRING {
            if found != Some(Type::STRING) {
                return Err(format!("{context}: expected string, found {found:?}"));
            }
        } else if found == Some(Type::STRING) {
            return Err(format!("{context}: cannot assign string to {expected:?}"));
        }
        Ok(())
    }

    // ------------------------------------------------------------------
    // Small helpers
    // ------------------------------------------------------------------

    /// Write a dummy value into every variable/scratch slot so the VM's heap
    /// allocator (used by `NEW`) will not hand those indices out to objects.
    fn reserve_symbol_slots(&mut self) -> Result<(), String> {
        let mut slots = self.symbols.slots.values().copied().collect::<Vec<_>>();
        slots.extend(self.scratch_base..self.scratch_base + SCRATCH_SLOTS);
        slots.sort_unstable();
        slots.dedup();
        for slot in slots {
            self.push_int(0)?;
            self.store(slot)?;
        }
        Ok(())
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

    fn allocate_scratch(&mut self) -> Result<usize, String> {
        self.available_scratch.pop().ok_or_else(|| {
            "too many simultaneously live string temporaries (scratch pool exhausted)".to_string()
        })
    }

    fn free_scratch(&mut self, slot: usize) {
        self.available_scratch.push(slot);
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
