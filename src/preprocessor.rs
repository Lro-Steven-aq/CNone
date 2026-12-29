use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone)]
pub struct Preprocessor {
    source: String,
    source_path: Option<PathBuf>,
}

impl Preprocessor {
    pub fn new(source: &str) -> Self {
        Self {
            source: source.to_string(),
            source_path: None,
        }
    }

    /// Construct a preprocessor for a source file. Relative `@import` paths are
    /// resolved against this file's directory first.
    pub fn with_path(source: &str, path: impl AsRef<Path>) -> Self {
        Self {
            source: source.to_string(),
            source_path: Some(path.as_ref().to_path_buf()),
        }
    }

    pub fn preprocess(&mut self) -> Result<&str, String> {
        let mut imported = HashSet::new();
        self.preprocess_with_imports(&mut imported)?;
        Ok(&self.source)
    }

    fn preprocess_with_imports(&mut self, imported: &mut HashSet<PathBuf>) -> Result<(), String> {
        if let Some(path) = &self.source_path {
            if let Ok(canonical) = fs::canonicalize(path) {
                imported.insert(canonical);
            }
        }
        self.remove_comments();
        self.process_imports(imported)
    }

    fn process_imports(&mut self, imported: &mut HashSet<PathBuf>) -> Result<(), String> {
        let mut result = String::new();

        for line in self.source.lines() {
            let trimmed = line.trim_start();

            if let Some(rest) = trimmed.strip_prefix("@import") {
                if rest.is_empty() || rest.starts_with(char::is_whitespace) {
                    let target = Self::parse_import_target(rest)?;
                    if target == "stdlib" {
                        // The VM provides its standard library natively and
                        // cnone does not have a separate stdlib source file.
                        continue;
                    }

                    let path = self.resolve_import_path(&target)?;
                    let canonical = fs::canonicalize(&path)
                        .map_err(|error| format!("cannot resolve import `{target}`: {error}"))?;
                    if imported.contains(&canonical) {
                        continue;
                    }
                    let content = fs::read_to_string(&path)
                        .map_err(|error| format!("cannot read import `{target}`: {error}"))?;

                    imported.insert(canonical);
                    let mut child = Preprocessor::with_path(&content, &path);
                    child.preprocess_with_imports(imported)?;
                    result.push_str(&child.source);
                    if !result.ends_with('\n') {
                        result.push('\n');
                    }
                    continue;
                }
            }

            if trimmed.starts_with('#') {
                return Err(format!(
                    "unsupported directive `{}`; only `@import` is supported",
                    trimmed.trim()
                ));
            }
            if trimmed.starts_with('@') {
                return Err(format!(
                    "unsupported directive `{}`; only `@import` is supported",
                    trimmed.trim()
                ));
            }

            result.push_str(line);
            result.push('\n');
        }

        self.source = result;
        Ok(())
    }

    fn parse_import_target(rest: &str) -> Result<String, String> {
        let target = rest.trim();
        if target.is_empty() {
            return Err("`@import` requires a library path or `stdlib`".to_string());
        }

        for (open, close) in [('<', '>'), ('"', '"'), ('\'', '\'')] {
            if target.starts_with(open) {
                if target.len() < 2 || !target.ends_with(close) {
                    return Err(format!(
                        "unterminated quoted or angled import target: {target}"
                    ));
                }
                let inner = target[1..target.len() - 1].trim();
                if inner.is_empty() {
                    return Err("`@import` requires a non-empty target".to_string());
                }
                return Ok(inner.to_string());
            }
        }

        Ok(target.to_string())
    }

    fn resolve_import_path(&self, target: &str) -> Result<PathBuf, String> {
        let requested = Path::new(target);
        let mut candidates = Vec::new();

        if requested.is_absolute() {
            candidates.push(requested.to_path_buf());
        } else {
            if let Some(directory) = self.source_path.as_ref().and_then(|path| path.parent()) {
                candidates.push(directory.join(requested));
            }
            candidates.push(requested.to_path_buf());
        }

        for candidate in &candidates {
            if candidate.is_file() {
                return Ok(candidate.clone());
            }
        }

        let tried = candidates
            .iter()
            .map(|candidate| candidate.display().to_string())
            .collect::<Vec<_>>()
            .join(", ");
        Err(format!(
            "unable to resolve import `{target}` (tried: {tried})"
        ))
    }

    fn remove_comments(&mut self) {
        let content = self.source.clone();
        let mut chars = content.chars().peekable();
        let mut result = String::with_capacity(content.len());
        let mut quote: Option<char> = None;

        while let Some(_char) = chars.next() {
            // Comment markers inside string or character literals are data.
            if let Some(delimiter) = quote {
                result.push(_char);
                if _char == '\\' {
                    if let Some(escaped) = chars.next() {
                        result.push(escaped);
                    }
                } else if _char == delimiter {
                    quote = None;
                }
                continue;
            }
            if _char == '"' || _char == '\'' {
                quote = Some(_char);
                result.push(_char);
                continue;
            }

            if _char == '/' {
                match chars.peek() {
                    Some(&'/') => {
                        chars.next();
                        for _c_ in chars.by_ref() {
                            if _c_ == '\n' {
                                result.push('\n');
                                break;
                            }
                        }
                    }
                    Some(&'*') => {
                        chars.next();
                        let mut prev = '\0';
                        let mut is_end = false;
                        let mut newline_count = 0;
                        for _c_ in chars.by_ref() {
                            if _c_ == '\n' {
                                newline_count += 1;
                            }
                            if prev == '*' && _c_ == '/' {
                                is_end = true;
                                break;
                            }
                            prev = _c_;
                        }
                        if is_end {
                            if newline_count != 0 {
                                for _ in 0..newline_count {
                                    result.push('\n');
                                }
                            } else {
                                result.push(' ');
                            }
                        } else {
                            panic!("Unterminated comments block.");
                        }
                    }
                    _ => result.push('/'),
                }
            } else {
                result.push(_char);
            }
        }

        self.source = result;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stdlib_import_is_accepted() {
        let mut preprocessor = Preprocessor::new("@import stdlib\nvar x = 1;\n");
        let output = preprocessor.preprocess().expect("preprocess failed");
        assert!(output.contains("var x = 1;"));
        assert!(!output.contains("@import"));
    }

    #[test]
    fn unsupported_hash_directive_is_rejected() {
        let mut preprocessor = Preprocessor::new("#define X 1\n");
        assert!(preprocessor.preprocess().is_err());
    }

    #[test]
    fn imports_relative_to_the_source_file() {
        let mut preprocessor = Preprocessor::with_path(
            "@import import_lib.cnone\nfunction main() Noreturn { helper(); }\n",
            "tests/import_test.cnone",
        );
        let output = preprocessor.preprocess().expect("preprocess failed");
        assert!(output.contains("function helper"));
        assert!(!output.contains("@import"));
    }
}
