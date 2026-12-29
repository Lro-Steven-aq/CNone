# cnone Architecture

## Overview

cnone is a small compiler for a custom language. It is split into a
front end (preprocessor, lexer, parser) and a back end that targets the
VM located in [`../vm`](../../../vm).

The front end is implemented in this repository. The back end reuses the
VM's instruction set and binary IR encoder through the `vm_core` and
`vm_compiler` crates. cnone does not define its own target IR.

```graph
.cnone source
     │
     ▼
Preprocessor        remove comments, process @import
     │
     ▼
Lexer               Token + source span
     │
     ▼
Parser              Program / Function / Statement / Expression
     │
     ▼
backend::compile
     ├── CodeGenerator(entry)      globals, top-level statements, main
     └── CodeGenerator(function)   one module per non-main function
                  │
                  ▼
          vm_compiler::compile
                  │
                  ▼
     <output>.ir + <output dir>/lib/<function>.ir
                  │
                  ▼
            vm_runtime
```

## Repository layout

| Path | Responsibility |
| --- | --- |
| [`src/main.rs`](../../src/main.rs) | Process entry point; forwards the CLI result to an exit code. |
| [`src/ui.rs`](../../src/ui.rs) | `clap` arguments and the complete compile pipeline. |
| [`src/preprocessor.rs`](../../src/preprocessor.rs) | Comment removal and `@import` preprocessing. |
| [`src/lexer.rs`](../../src/lexer.rs) | `logos` tokenizer; produces `(Token, Span)` pairs. |
| [`src/parser.rs`](../../src/parser.rs) | Parser module entry point; re-exports the AST modules. |
| [`src/parser/program.rs`](../../src/parser/program.rs) | Recursive-descent parser and the top-level `Program` AST. |
| [`src/parser/functions.rs`](../../src/parser/functions.rs) | `Function` AST node. |
| [`src/parser/variables.rs`](../../src/parser/variables.rs) | `Variable` declaration and legacy slot-table types. |
| [`src/parser/stmt.rs`](../../src/parser/stmt.rs) | Statement AST. |
| [`src/parser/expressions.rs`](../../src/parser/expressions.rs) | Expression and operator AST. |
| [`src/types.rs`](../../src/types.rs) | cnone source types (`int`, `float`, `char`, `string`/`String`, `noreturn`). |
| [`src/errors.rs`](../../src/errors.rs) | Front-end `CompilerError` with a source span. |
| [`src/backend.rs`](../../src/backend.rs) | Turns a `Program` into VM IR and writes the output layout. |
| [`src/code_generator.rs`](../../src/code_generator.rs) | Lowers AST statements/expressions to VM instructions. |
| [`Cargo.toml`](../../Cargo.toml) | Path dependencies on `../vm/crates/vm_core` and `../vm/crates/vm_compiler`. |

## Front end

### Preprocessor

`Preprocessor::preprocess` is the first stage. It strips `//` and `/* ... */`
comments, preserving comment markers inside string or character literals, and
processes `@import` directives. `@import` is the only supported directive: a
`#`-prefixed or other `@` directive is an error.

- `@import <path>` recursively preprocesses and inlines the named file. A
  relative path is resolved against the importing file's directory first and
  then the current working directory; `<...>` and quoted forms are accepted.
- `@import stdlib` is accepted as the built-in standard library target. The VM
  provides its standard library natively, so cnone currently has no separate
  stdlib source to inline.
- Re-importing the same canonical file is ignored, which also prevents import
  cycles.

The parser therefore sees a comment-free, import-expanded source string.

### Lexer

`tokenize` in [`lexer.rs`](../../src/lexer.rs) converts the preprocessed source
into `Vec<(Token, Range<usize>)>`. Spans are retained so parser errors can
point at the offending source range.

The token set includes keywords, type names, punctuation, operators, integer /
float / character / string literals, identifiers, and `EOF`. String literals
are double quoted and support `\n`, `\r`, `\t`, `\0`, `\\`, `\"`, and `\'`
escapes. Identifiers include built-in call names such as `print`; the parser
does not special-case them.

### Parser and AST

[`program.rs`](../../src/parser/program.rs) contains a recursive-descent
parser. The result is a `Program`:

```rust
pub struct Program {
    pub functions: Vec<Function>,
    pub globals: Vec<Variable>,
    pub statements: Vec<Statement>,
    pub errors: Vec<CompilerError>,
}
```

- `functions` contains all `function` declarations.
- `globals` contains top-level variable declarations such as `var x = 1;` or
  `int x;`.
- `statements` contains top-level statements that are not inside a function.
  They are emitted into the entry module before `main`. This also allows a
  program without a `main` function.
- `errors` collects parser errors. The parser attempts to recover and continue
  so multiple errors can be reported. Code generation refuses to run when the
  error list is non-empty.

Statements (`Statement` in [`stmt.rs`](../../src/parser/stmt.rs)):

- `VariableDefinitions(Variable)`
- `Expression(Expression)`
- `If(condition, then_block, optional_else_block)`
- `While(condition, body)`
- `Block(statements)`

Expressions (`Expression` in
[`expressions.rs`](../../src/parser/expressions.rs)) support integer, float,
character, and string literals; identifiers; unary `-` and `!`; binary
arithmetic, comparison, and logical operators; assignment; function calls;
and method calls such as `value.concat(other)`.

Operator precedence is implemented as a chain of parser functions: assignment
is lowest, followed by logical OR, logical AND, equality, relational,
additive, and multiplicative operators, with unary and primary expressions at
the top.

## Back end

### Module responsibilities

The back end is split in two:

1. [`code_generator.rs`](../../src/code_generator.rs) lowers AST nodes to
   `vm_core::instruction::Instruction` and `vm_core::constant_pool::ConstantPool`.
2. [`backend.rs`](../../src/backend.rs) decides which modules to generate,
   invokes `vm_compiler::compile` for each module, and writes the resulting
   files.

`CodeGenerator` knows nothing about `vm_runtime`; it only produces an
instruction stream. `backend.rs` knows the VM's module layout, not the details
of individual AST nodes. This keeps instruction selection separate from
program organization.

### Symbols and heap slots

The VM uses a stack and a shared heap. cnone variables are mapped to heap
slots by `CodeGenerator::collect_symbols`. The resulting `SymbolTable` holds
both the slot assignment and each variable's cnone type:

- Every lexical scope has a path: `g` for the global scope, `f/<function>` for
  a function body, and nested paths such as `f/main/0`, `f/main/2.then`, or
  `f/main/3.body` for blocks and branches.
- A declaration's key is `<scope-path>::<name>`.
- Slot indexes are allocated once, before any module is generated, so all
  modules use the same numeric slot for the same declaration.

This pre-pass is needed because function modules are written as separate IR
files and cannot refer to each other's compile-time symbol tables. The recorded
types enable best-effort type inference in the generator for validating string
method calls and choosing string operations; the `SymbolTable` also records
user-defined function parameter types for call checking.

Code generation mirrors the same scope paths with a stack of `ScopeFrame`s.
Local bindings are added when their declaration is generated, so a local
variable becomes visible at its declaration and inner declarations can shadow
outer ones. Globals are preloaded into the global frame because they are
predeclared and preinitialized before top-level code runs. Blocks, `if`/`else`
branches, and `while` bodies each introduce a lexical scope. Each frame records
the string-valued declarations that must be released when the scope ends. All function calls still share the VM heap, so recursion and
re-entrant calls need additional conventions (see Limitations).

### Entry module

`backend::compile` creates one `CodeGenerator` for the entry module.
`generate_entry` emits, in order:

1. Reservation of every variable slot and scratch slot (a dummy write to each).
2. Pre-initialization of global string slots to empty strings.
3. Initialization of global variables.
4. Top-level statements.
5. Zero initialization of `main`'s parameters.
6. The body of `main`, then release of the `main` scope.
7. Release of the global scope, then `EXIT`.

Slot reservation is required because the VM stores both variables and heap
objects in the same index space. Without it, a `NEW` instruction for a string
literal could allocate an index that cnone later uses as a variable slot.
Reserving all variable and scratch slots in the entry module makes the VM's
allocator start after them, so function modules can rely on the same slots
later.

`main` has no caller that could push arguments, so its parameters are given
their type's zero value. Global string slots are pre-initialized so a global
reference during another global's initializer still sees a valid empty string.
Global initialization lives only in the entry module; library function modules
assume the entry module has already run.

### Function modules

Every function other than `main` is compiled into its own module. The generated
module begins with a parameter prologue:

- the caller pushes arguments from left to right;
- the VM stack therefore has the last argument on top;
- the callee stores parameters from last to first into their heap slots.

The prologue takes ownership of each string argument reference. The module then
contains the function body, releases all string variables in the function body
scope (including parameters), and ends with `EXIT`. The module is written as
`lib/<function-name>.ir` next to the entry IR file.

When the VM executes `CALL <name>` it resolves the name through its builtin
registry first and then through `lib/<name>.ir` / `lib/<name>.vmasm`. cnone
therefore emits `CALL` with a string constant for both builtins and user
functions.

### Expression lowering

The VM is a stack machine. Expression generation is arranged around its
instruction semantics:

- `ADD` and `MULTIPLE` are commutative; left then right works directly.
- `MINUS` and `DIVIDE` compute `top ? below`, so the generator pushes the right
  operand first and the left operand second.
- `CMP` produces `-1`, `0`, or `1` for `top ? below`; comparison expressions
  are materialized into explicit `0`/`1` booleans.
- Logical `&&` and `||` are lowered with short-circuit labels.
- Unary negation is lowered as `value; push 0; MINUS`.
- The string method `s.concat(x)` is lowered to the VM builtin
  `std/string/concat`; string `+` and string comparisons are rejected.

The VM has no modulo instruction, so `%` currently produces a backend error.
cnone has no return value yet; return types are parsed but calls are treated as
statement-level operations.

### Strings and heap objects

The two source type names `string` and `String` are aliases for the same cnone
string type. A string literal lowers to `NEW string <literal>`, which allocates
a VM string object and pushes its pointer. String variables therefore hold heap
pointers, not inline values. The heap slot immediately after each object stores
the object's reference count.

String concatenation uses the method-call syntax `s.concat(x)`. The parser
recognizes `.<method>(...)` after any primary expression, and the generator
validates the call with best-effort static types: `expr_type` looks up
identifier types from the symbol table and propagates through assignments,
method calls, and literals. The method emits:

```text
receiver
copy
store scratch
argument
copy
load scratch
call std/string/concat
release
```

The VM concat builtin treats the top pointer as the destination, appends the
string below it, and consumes both pointers. The `copy`/scratch sequence keeps
one receiver reference as the result; after the call the argument reference is
released. Because concat mutates the destination object rather than allocating
a new string, `s.concat(x)` changes the object referenced by `s`; variables
sharing that pointer observe the change. String equality and ordering
comparisons are not implemented by the target VM and are rejected by the
generator. The binary `+` operator remains numeric-only.

### String memory

Strings are reference counted rather than garbage collected. The compiler
maintains the counts emitted in the VM's heap slots:

- A `NEW` string starts with count 1.
- Reading a string variable for an expression emits a retain and therefore
  produces an owned stack reference.
- Assignments, global initialization, declarations, and function parameter
  prologues transfer ownership into slots.
- Scope exit releases every string variable declared in that scope. `if`/`else`
  branches and `while` bodies are scopes; `while` bodies release on every
  iteration. Function parameters are part of the function body scope, and
  globals are released at the end of the entry module.
- Builtin calls release the string arguments they consume; user-function
  arguments transfer ownership to the callee.
- `release` decrements the count and frees the string object when it reaches
  zero. It does **not** free the adjacent refcount slot: that slot stays
  reserved for the object slot's reuse, which keeps object/refcount pairing
  intact across VM free-list reuse.

The generator reserves scratch heap slots in the entry module alongside
variable slots. Scratch slots hold non-owning pointer helpers and are never
handed out by `NEW`. If more than the reserved number of string temporaries are
simultaneously live during compilation, generation fails with an error.

Aliasing remains safe with respect to reclamation: a string shared by several
variables or parameters survives until the last reference is released. The
remaining memory limitations are that reference counting only covers strings
created by cnone, and recursion still reuses the same variable slots (see
Limitations).

### Control flow and labels

`if` and `while` are lowered using symbolic labels:

- a conditional branch uses `JUMPIFTRUE`, which jumps when the top of the stack
  is non-zero;
- "jump if zero" is emitted as `JUMPIFTRUE <skip>` followed by an unconditional
  `JUMP <target>`;
- labels are recorded as instruction positions and jump operands are patched
  after the whole module has been emitted.

The generated code uses VM constants as jump targets: a jump operand points to
a constant-pool entry holding `Value::Pointer(position)`.

### `print`

In cnone, `print(x)` means "print `x` and then a newline". Code generation emits
the VM's `CALL print` and then the inline newline sequence:

```text
push 10
call printch
```

This is exactly what the VM's `../vm/lib/newline.vmasm` contains. Inlining it
keeps generated entry IR self-contained and avoids requiring an extra library
file (and therefore an extra `VM_LIB_PATH` dependency) just to print a value.

### IR encoding and files

`backend::compile` passes each generated instruction stream and constant pool
to `vm_compiler::compile`, which produces the VM's binary IR format. The result
is a `CompiledProgram`:

- `entry` is the entry IR payload.
- `libraries` contains `(function_name, bytes)` for every non-main function.

`CompiledProgram::write_to`:

- creates the parent directory of the output path;
- writes the entry payload to the output path;
- creates `<output parent>/lib` when libraries exist;
- writes each library module as `<output parent>/lib/<name>.ir`.

If the output path is omitted, the CLI derives it from the input path by
replacing the extension with `.ir`.

Because the VM's default library path is `lib`, a program with user functions
can be run either from the output directory (where `lib/` is found) or from
anywhere with `VM_LIB_PATH` pointing at the generated library directory.

## Error handling

- Front-end errors are `CompilerError` values containing a message and source
  span. The parser collects them in `Program::errors`.
- Backend errors are `BackendError`: either a generation/IR encoding message or
  an I/O error from writing outputs.
- `Args::compile` stops before code generation if parser errors exist, converts
  backend errors to human-readable messages, and returns an error to `main`.
- `main` prints the error to stderr and exits with status `1`.

## CLI flow

`Args::compile` in [`ui.rs`](../../src/ui.rs) is the orchestrator:

```
read file
  -> Preprocessor::preprocess
  -> lexer::tokenize
  -> parser::parse
  -> backend::compile
  -> CompiledProgram::write_to
  -> print output paths and a suggested vm_runtime command
```

Example:

```shell
cargo run --release -- tests/test.cnone
../vm/target/release/vm_runtime run tests/test.ir
```

For programs with user functions:

```shell
cargo run --release -- tests/functions.cnone
VM_LIB_PATH=tests/lib ../vm/target/release/vm_runtime run tests/functions.ir
```

## Dependency direction

The dependency is one-way:

```
cnone front end
     │
     ▼
vm_core + vm_compiler            (path dependencies in Cargo.toml)
```

cnone does not link against `vm_runtime`. The runtime is an external user of
the generated `.ir` files. This means the compiler can be used as a library or
CLI without embedding the interpreter, and the VM runtime can be replaced with
another compatible runner.

## Extending the compiler

- **New token**: add it to `Token` in `lexer.rs`; update the parser and AST as
  needed.
- **New statement**: add a `Statement` variant, parse it in `program.rs`, collect
  any declared variables in `CodeGenerator::collect_symbols`, and lower it in
  `CodeGenerator::emit_statement`.
- **New expression**: add an `Expression`/operator variant, parse it, then map
  it to one or more VM instructions in `emit_expr` (or `emit_bool_value` for
  boolean contexts).
- **New builtin call**: `emit_call` emits the call by name. If the builtin needs
  special lowering (as `print` does), handle the name there.
- **New variable storage model**: `collect_symbols` is the single place that
  defines the slot namespace; changing scoping or qualification rules should
  start there.

## Limitations and open work

- cnone has no return values, so a function call cannot currently be used as a
  value.
- The VM has no modulo instruction; `%` is not supported.
- Variables are shared heap slots, so recursion and re-entrant calls overwrite
  the same slots and can also break reference-count cleanup.
- Reference counting covers strings created by cnone; string objects created
  by arbitrary VM builtins are not managed by the compiler.
- String `concat` mutates the receiver object because the VM's
  `std/string/concat` does not allocate a fresh result string. String
  comparison/ordering is not supported.
- Type checking is partial: variable types are collected and used to validate
  string methods, calls, and assignments, but other type combinations are not
  fully validated.
- The compiler reserves a fixed scratch pool for string temporaries; programs
  with too many simultaneously live temporaries fail code generation.
- The project's legacy structure diagram is kept for historical context only;
  the compiler pipeline described above is the current architecture.
