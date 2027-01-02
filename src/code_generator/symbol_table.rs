use std::collections::HashMap;

use crate::types::Type;

/// The shared VM heap-slot assignment and cnone types for every variable.
#[derive(Clone, Default)]
pub struct SymbolTable {
    pub slots: HashMap<String, usize>,
    pub types: HashMap<String, Type>,
    /// Parameter types of user-defined functions (used for call checking).
    pub functions: HashMap<String, Vec<Type>>,
}
