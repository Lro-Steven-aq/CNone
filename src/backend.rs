//! The bridge between cnone and the VM backend in `../vm`.
//!
//! cnone produces one entry program plus one module per user function. The
//! VM runtime resolves a `call <name>` by looking up `lib/<name>.ir`, so the
//! entry IR is written to the requested output path and every other function
//! is written into a `lib` directory next to it.

use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

use thiserror::Error;

use crate::code_generator::{CodeGenerator, GeneratedModule};
use crate::parser::program::Program;

#[derive(Debug, Error)]
pub enum BackendError {
    #[error("{0}")]
    Message(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub type BackendResult<T> = Result<T, BackendError>;

impl From<String> for BackendError {
    fn from(message: String) -> Self {
        Self::Message(message)
    }
}

/// Binary IR ready to be written to disk.
pub struct CompiledProgram {
    pub entry: Vec<u8>,
    pub libraries: Vec<(String, Vec<u8>)>,
}

impl CompiledProgram {
    /// The directory the VM will consult for `call <name>`.
    pub fn library_dir(output: &Path) -> PathBuf {
        output
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .join("lib")
    }

    pub fn write_to(&self, output: &Path) -> BackendResult<()> {
        if let Some(parent) = output.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        fs::write(output, &self.entry)?;

        if self.libraries.is_empty() {
            return Ok(());
        }

        let library_dir = Self::library_dir(output);
        fs::create_dir_all(&library_dir)?;
        for (name, bytes) in &self.libraries {
            fs::write(library_dir.join(format!("{name}.ir")), bytes)?;
        }
        Ok(())
    }
}

/// Compile a parsed cnone program to the VM's binary IR.
pub fn compile(program: &Program) -> BackendResult<CompiledProgram> {
    if !program.errors.is_empty() {
        return Err(BackendError::Message(format!(
            "cannot generate code for a program with {} parser error(s): {:?}",
            program.errors.len(),
            program.errors
        )));
    }

    let mut function_names = HashSet::new();
    for function in &program.functions {
        if !function_names.insert(function.name.as_str()) {
            return Err(BackendError::Message(format!(
                "duplicate function `{}`",
                function.name
            )));
        }
    }

    let symbols = CodeGenerator::collect_symbols(program);

    // 1. The entry module: globals, top-level statements and `main`.
    let mut entry_generator = CodeGenerator::new(symbols.clone());
    entry_generator.generate_entry(&program.globals, &program.statements, program.main())?;
    let entry = finish_module(entry_generator.finish()?)?;

    // 2. Every other function becomes a module the VM can load from `lib/`.
    let mut libraries = Vec::new();
    for function in &program.functions {
        if function.name == "main" {
            continue;
        }
        let mut generator = CodeGenerator::new(symbols.clone());
        generator.generate_function(function)?;
        let bytes = finish_module(generator.finish()?)?;
        libraries.push((function.name.clone(), bytes));
    }

    Ok(CompiledProgram { entry, libraries })
}

fn finish_module(module: GeneratedModule) -> BackendResult<Vec<u8>> {
    vm_compiler::compile(module.instructions, module.constant_pool)
        .map_err(|error| BackendError::Message(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::tokenize;
    use crate::parser::parse;

    fn compile_source(source: &str) -> CompiledProgram {
        let tokens = tokenize(source).expect("lexer error");
        let program = parse(tokens);
        assert!(
            program.errors.is_empty(),
            "parser errors: {:?}",
            program.errors
        );
        compile(&program).expect("backend error")
    }

    #[test]
    fn main_becomes_the_entry_module() {
        let compiled = compile_source(
            r#"
            function main(int n) Noreturn {
                int a = 9;
                print(a);
            }
            "#,
        );
        assert!(!compiled.entry.is_empty());
        assert!(compiled.libraries.is_empty());
    }

    #[test]
    fn other_functions_become_library_modules() {
        let compiled = compile_source(
            r#"
            function add(int a, int b) int {
                print(a + b);
            }
            function main(int n) Noreturn {
                add(1, 2);
            }
            "#,
        );
        assert_eq!(
            compiled
                .libraries
                .iter()
                .map(|(name, _)| name.as_str())
                .collect::<Vec<_>>(),
            vec!["add"]
        );
        assert!(!compiled.libraries[0].1.is_empty());
    }

    #[test]
    fn compiles_string_literals_and_concatenation() {
        let compiled = compile_source(
            r#"
            function main() Noreturn {
                String s = "a".concat("b");
                print(s);
            }
            "#,
        );
        let (instructions, constant_pool) = vm_compiler::load(&compiled.entry).expect("invalid IR");
        assert!(
            instructions.iter().any(|instruction| matches!(
                instruction,
                vm_core::instruction::Instruction::NEW(..)
            ))
        );
        assert!((0..constant_pool.len()).any(|index| matches!(
            constant_pool.get(index as u32),
            vm_core::constant_pool::Constant::String(value) if value.as_ref() == "std/string/concat"
        )));
    }

    #[test]
    fn releases_string_variables_when_scope_ends() {
        let compiled = compile_source(
            r#"
            function main() Noreturn {
                {
                    String s = "x";
                    print(s);
                }
            }
            "#,
        );
        let (instructions, _) = vm_compiler::load(&compiled.entry).expect("invalid IR");
        assert!(
            instructions.iter().any(|instruction| matches!(
                instruction,
                vm_core::instruction::Instruction::FREEI()
            ))
        );
    }
}
