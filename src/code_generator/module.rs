
use vm_core::{constant_pool::ConstantPool, instruction::Instruction};

/// A generated module, before it is turned into binary IR.
pub struct GeneratedModule {
    pub instructions: Vec<Instruction>,
    pub constant_pool: ConstantPool,
}