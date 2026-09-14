
use std::error::Error;
use toml::{self, Value};
use clap::Parser;

use crate::errors::{IError, OError, UError};

#[derive(Parser, Debug)]
#[clap(author, about, long_about = None)]
pub struct Args {
    // #[arg(required_unless_present = "version")]
    file_path: Option<String>,

    #[arg(long, short, conflicts_with_all = [
        "file_path",
        "author"
        ])]
    version: bool,

    #[arg(long, short)]
    output: Option<String>,

    #[arg(long, conflicts_with_all = [
        "file_path",
        "version"
    ])]
    author: bool,

}

impl Args {
    pub fn version(&self) -> Result<String, Box<dyn Error>> {
        let err = Box::new(UError {message: "No version found".to_string()});
        if self.version {
            let content = include_str!("../Cargo.toml");
            let table = content.parse::<toml::Table>()?;
            match table["package"]["version"].as_str() {
                Some(string) => Ok(string.to_string()),
                None => Err(err),
            }
        } else {
            Err(err)
        }
    }
    // pub fn author(&self) -
}

#[cfg(test)]
mod test_ {
    use clap::Parser;
    use super::Args;

    #[test]
    fn test_args_file_parser() {
        let result = Args::try_parse_from(
            [
                "cnone", 
                "./parser"
                ]
            ).unwrap();
        assert_ne!(result.file_path, None);
    }

    #[test]
    fn test_args_version() {
        let result = Args::try_parse_from(
            [
                "cnone",
                "--version"
            ]
        ).unwrap();
        assert!(result.version);
    }

    #[test]
    fn test_author() {
        let result = Args::try_parse_from(
            [
                "cnone",
                "--author"
            ]
        ).unwrap();
        assert!(result.author);
    }

    #[test]
    fn test_main() {
        let result = Args::try_parse_from(
            [
                "cnone",
                "./.././doc/./dev/cnone-structure.drawio.svg",
                "-o",
                "./em"
            ]
        ).unwrap();
        println!("{:#?}", result);
    }

    #[test]
    fn test_function_version() {
        let result = Args::try_parse_from(
            [
                "cnone",
                "-v"
            ]
        ).unwrap();
        println!("{:?}", result.version())
    }
}