use std::{
    error::Error,
    fs, io,
    path::{Path, PathBuf},
};

use clap::Parser;

use crate::backend::{self, CompiledProgram};
use crate::lexer::tokenize;
use crate::parser::parse;
use crate::preprocessor::Preprocessor;

#[derive(Parser, Debug)]
#[clap(author, about, long_about = None)]
pub struct Args {
    pub file_path: Option<String>,

    #[arg(long, short)]
    pub output: Option<String>,
}

impl Args {
    pub fn compile(&self) -> Result<(), Box<dyn Error>> {
        let input = self
            .file_path
            .as_deref()
            .ok_or_else(|| io::Error::other("an input file is required"))?;

        let source = fs::read_to_string(input)?;
        let mut preprocessor = Preprocessor::with_path(&source, input);
        let preprocessed = preprocessor
            .preprocess()
            .map_err(|error| io::Error::other(format!("preprocessor error: {error}")))?;
        let tokens = tokenize(preprocessed)
            .map_err(|errors| io::Error::other(format!("lexer error(s): {errors:?}")))?;

        let program = parse(tokens);
        if !program.errors.is_empty() {
            return Err(io::Error::other(format!("parser error(s): {:?}", program.errors)).into());
        }

        let compiled =
            backend::compile(&program).map_err(|error| io::Error::other(error.to_string()))?;

        let output = self
            .output
            .as_deref()
            .map(PathBuf::from)
            .unwrap_or_else(|| default_output_path(input));

        compiled
            .write_to(&output)
            .map_err(|error| io::Error::other(error.to_string()))?;

        println!("wrote {}", output.display());
        if !compiled.libraries.is_empty() {
            let lib_dir = CompiledProgram::library_dir(&output);
            println!(
                "wrote {} function module(s) to {}",
                compiled.libraries.len(),
                lib_dir.display()
            );
            println!(
                "run with: VM_LIB_PATH={} vm_runtime run {}",
                lib_dir.display(),
                output.display()
            );
        } else {
            println!("run with: vm_runtime run {}", output.display());
        }

        Ok(())
    }
}

fn default_output_path(input: &str) -> PathBuf {
    let mut output = Path::new(input).to_path_buf();
    output.set_extension("ir");
    output
}
