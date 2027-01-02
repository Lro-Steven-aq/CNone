use std::collections::HashMap;

use crate::types::Type;




/// One lexical scope while generating code.
#[derive(Clone)]
pub struct ScopeFrame {
    pub bindings: HashMap<String, (usize, Type)>,
    /// String-valued variables that must be released when this scope ends.
    pub release_slots: Vec<usize>,
}