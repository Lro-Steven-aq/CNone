# cnone Language Grammar

**Languages / 语言:** English | [简体中文](grammar.zh-CN.md)

This document records the syntax accepted by the current cnone parser. It is
an EBNF-style grammar plus notes on lexical structure, preprocessing, and the
semantic restrictions currently enforced by the backend.

## Notation

- `"text"` is a literal token.
- Juxtaposition means sequence: `a b`.
- `a | b` means alternative.
- `[ a ]` means optional.
- `{ a }` means zero or more repetitions.
- `IDENT`, `INTEGER`, `FLOAT`, `CHAR`, and `STRING` are lexical tokens
  described below.

## Program structure

```
program         ::= { top_level_item }
top_level_item  ::= function_decl
                  | variable_decl
                  | statement

function_decl   ::= "function" IDENT "(" param_list ")" [ type ] block

param_list      ::= [ param { "," param } [ "," ] ]
param           ::= type IDENT

variable_decl   ::= typed_decl | var_decl
typed_decl      ::= type IDENT [ "=" expression ] ";"
var_decl        ::= "var" IDENT [ type ] [ "=" expression ] ";"
```

`var` declarations default to `int` when the optional type is omitted:

```cnone
var x;          // int
var y = 1;      // int
var z int = 2;
```

A typed declaration is the form used inside functions:

```cnone
int a;
int b = 9;
string s = "hello";
```

The parser also accepts top-level declarations and statements. Top-level
statements are emitted into the entry module before `main`; declarations at the
top level become globals. A program does not have to define `main` for parsing
to succeed.

The optional function return type is parsed but cnone does not currently have
`return` statements or function return values. `main` is an ordinary function
declaration from the parser's point of view.

## Blocks and statements

```
block      ::= "{" { statement } "}"

statement  ::= block
             | "if" "(" expression ")" statement [ "else" statement ]
             | "while" "(" expression ")" statement
             | variable_decl
             | ";"
             | expression ";"
```

Notes:

- An `if` or `while` branch may be a block or any single statement. `else`
  associates with the nearest `if`.
- `;` is an empty statement.
- A statement beginning with a type keyword (`int`, `char`, `float`, `string`,
  `String`, `noreturn`, `Noreturn`) or `var` is parsed as a declaration.
- There is no `return`, `break`, `continue`, `for`, or `switch` statement yet.
- Blocks, `if`/`else` branches, and `while` bodies introduce lexical scopes. A
  local variable is visible from its declaration to the end of its enclosing
  scope, while top-level globals are predeclared. String variables are released
  when their scope ends.
- Conditions are evaluated for truthiness; the VM's `JUMPIFTRUE` treats a
  non-zero value as true. Comparison expressions produce `0` or `1`.

## Types

```
type ::= "int"
       | "char"
       | "float"
       | "string"
       | "String"
       | "noreturn"
       | "Noreturn"
```

`string` and `String` are aliases for the same cnone string type. Likewise,
`noreturn` and `Noreturn` are aliases. Type names are keywords and therefore
cannot be used as identifiers. At the moment the backend does not perform full
type checking; in particular, `noreturn` is parsed anywhere a type is allowed.

## Expressions and precedence

```
expression      ::= assignment

assignment      ::= logical_or [ "=" assignment ]

logical_or      ::= logical_and { "||" logical_and }
logical_and     ::= equality { "&&" equality }
equality        ::= relational { ( "==" | "!=" ) relational }
relational      ::= additive { ( ">" | ">=" | "<" | "<=" ) additive }
additive        ::= multiplicative { ( "+" | "-" ) multiplicative }
multiplicative  ::= unary { ( "*" | "/" | "%" ) unary }
unary           ::= ( "-" | "!" | "+" ) unary
                  | postfix

postfix         ::= primary { "." IDENT "(" argument_list ")" }

primary         ::= literal
                  | IDENT "(" argument_list ")"
                  | IDENT
                  | "(" expression ")"

argument_list   ::= [ expression { "," expression } [ "," ] ]

literal         ::= INTEGER
                  | FLOAT
                  | CHAR
                  | STRING
```

Precedence, from lowest to highest:

| Level | Operators | Associativity |
| --- | --- | --- |
| assignment | `=` | right |
| logical OR | `\|\|` | left |
| logical AND | `&&` | left |
| equality | `==`, `!=` | left |
| relational | `>`, `>=`, `<`, `<=` | left |
| additive | `+`, `-` | left |
| multiplicative | `*`, `/`, `%` | left |
| unary | prefix `-`, `!`, `+` | right |
| postfix | `.method(args)` | left |

Additional expression notes:

- Function calls are written `name(args)`. A call is only recognized when the
  callee is an identifier; an arbitrary parenthesized expression cannot be
  called directly.
- Method calls are postfix: `receiver.method(args)`. Calls can be chained. The
  current backend implements only `string.concat(string)`; other method names
  are rejected with a backend error.
- `+` is numeric-only. String concatenation uses the method form:

  ```cnone
  String s = "Hello, ";
  s.concat("world");
  print(s);
  ```

  `s.concat(x)` modifies the string object referenced by `s` in place and
  yields that same string. String comparison operators are not supported.
- `%` parses as an operator, but the target VM has no modulo instruction, so
  the backend currently rejects it.
- Assignment targets must be identifiers in generated code. The parser accepts
  any expression on the left side, but the backend reports an error for a
  non-identifier target.
- Unary `+` is accepted and has no effect.

## Lexical structure

### Whitespace and comments

Whitespace consists of spaces, tabs, carriage returns, line feeds, and form
feeds, and is ignored outside literals.

Comments are `// ...` line comments and `/* ... */` block comments. They are
removed by the preprocessor. Block comments are not nested. Comment markers
inside string or character literals are treated as literal data.

### Identifiers and keywords

```
IDENT       ::= [a-zA-Z_][0-9a-zA-Z_]*
```

The following words are reserved:

```
function  if  var  while  else
int  char  float  string  String  noreturn  Noreturn
```

`print` is not a keyword; it is an ordinary identifier that resolves to a VM
builtin at runtime.

### Literals

```
INTEGER     ::= [0-9]+
FLOAT       ::= [0-9]+ "." [0-9]+
```

Integer literals are parsed as `i64` by the lexer. Floating-point literals have
a mandatory integer part and fractional part; exponent notation and forms such
as `.5` or `1.` are not accepted.

A string literal is double quoted:

```
STRING      ::= '"' { escaped_character | ordinary_character } '"'
```

Raw newlines are not allowed inside string literals. Backslash escapes are
recognized for `\n`, `\r`, `\t`, `\0`, `\\`, `\"`, and `\'`. An unknown escape
sequence is a lexer error.

A character literal contains one character between single quotes:

```
CHAR        ::= "'" character "'"
```

Character literals currently do not support escape sequences; for example,
`'\n'` is not a valid character literal in the current lexer. (String literals
do support escapes.)

### Operators and punctuation

```
; , . ( ) { }
+ - * / % =
== != ! && || > >= < <=
```

### End of input

The lexer appends an `EOF` token. The parser stops at `EOF`.

## Preprocessing

Preprocessing runs before lexing. It removes comments and processes `@import`
directives. `@import` is the only supported directive; `#`-prefixed directives
and other `@` directives are rejected.

```
@import <path>
@import "path"
@import path
@import stdlib
```

Notes:

- `@import <path>`, `@import "path"`, `@import 'path'`, and a bare path are all
  accepted. The imported file is recursively preprocessed and inlined at the
  import site.
- A relative path is resolved against the directory of the importing file
  first, then against the current working directory.
- `@import stdlib` selects the built-in standard library target. The VM
  provides its standard library natively, so no cnone standard-library source
  is currently inlined.
- Re-importing the same canonical file is ignored; this also prevents import
  cycles.
- Comments are removed before imports are processed, and comment markers inside
  string or character literals are preserved as data.

## Examples

A valid program using functions, control flow, numeric arithmetic, and
strings:

```cnone
function add(int a, int b) int {
    int result = a + b;
    print(result);
}

function main() Noreturn {
    add(2, 3);

    int i = 3;
    while (i > 0) {
        if (i == 2) {
            print(i);
        } else {
            print(0);
        }
        i = i - 1;
    }

    String message = "Hello, ";
    message.concat("cnone");
    print(message);
}
```

A program with only top-level statements is also accepted and runs without a
`main` function:

```cnone
int value = 1;
value = value + 2;
print(value);
```

## Current semantic restrictions

These restrictions are not part of the grammar, but they affect whether an
accepted program can be compiled:

- Function calls do not produce values; there is no `return` statement.
- `print(x)` prints the value and then a newline.
- Only `string.concat(string)` is implemented as a string method.
- String `+` is rejected; string comparisons are rejected.
- `%` is rejected because the target VM has no modulo instruction.
- Variables use a shared VM heap, but blocks and branches introduce lexical
  scopes. String variables are reference counted and released when their scope
  ends; globals are released at program end.
- Function parameters and locals are allocated shared heap slots, so recursion
  and re-entrant calls require additional conventions.
