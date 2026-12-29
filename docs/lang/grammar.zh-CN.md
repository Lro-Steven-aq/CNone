# cnone 语言语法

**Languages / 语言:** [English](grammar.md) | 简体中文

本文档记录当前 cnone 解析器接受的语法。文档包含类 EBNF 语法，以及词法结构、
预处理和当前后端施加的语义限制说明。

## 记号约定

- `"text"` 表示字面记号。
- 相邻书写表示顺序连接：`a b`。
- `a | b` 表示可选分支。
- `[ a ]` 表示可选。
- `{ a }` 表示重复零次或多次。
- `IDENT`、`INTEGER`、`FLOAT`、`CHAR`、`STRING` 是下文描述的词法记号。

## 程序结构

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

省略可选类型时，`var` 声明默认使用 `int`：

```cnone
var x;          // int
var y = 1;      // int
var z int = 2;
```

带类型的声明是函数内部使用的形式：

```cnone
int a;
int b = 9;
string s = "hello";
```

解析器也接受顶层声明和顶层语句。顶层语句会生成到入口模块中，并在 `main`
之前执行；顶层声明会成为全局变量。从解析的角度看，程序不一定要定义 `main`。

函数的可选返回类型会被解析，但 cnone 目前还没有 `return` 语句，也没有函数
返回值。从解析器的角度看，`main` 只是一个普通的函数声明。

## 语句块与语句

```
block      ::= "{" { statement } "}"

statement  ::= block
             | "if" "(" expression ")" statement [ "else" statement ]
             | "while" "(" expression ")" statement
             | variable_decl
             | ";"
             | expression ";"
```

说明：

- `if` 或 `while` 的分支可以是语句块，也可以是任意单条语句。`else` 与最近的
  未配对 `if` 结合。
- `;` 是空语句。
- 以类型关键字（`int`、`char`、`float`、`string`、`String`、`noreturn`、
  `Noreturn`）或 `var` 开头的语句会被解析为声明。
- 目前还没有 `return`、`break`、`continue`、`for` 或 `switch` 语句。
- 语句块、`if`/`else` 分支和 `while` 循环体都会引入词法作用域。局部变量从
  声明处开始可见，直到其所在作用域结束；顶层全局变量会预先声明。字符串变量
  在作用域结束时释放。
- 条件按真值性求值；VM 的 `JUMPIFTRUE` 将非零值视为真。比较表达式产生
  `0` 或 `1`。

## 类型

```
type ::= "int"
       | "char"
       | "float"
       | "string"
       | "String"
       | "noreturn"
       | "Noreturn"
```

`string` 与 `String` 是同一个 cnone 字符串类型的别名。`noreturn` 与
`Noreturn` 也互为别名。类型名都是关键字，因此不能作为标识符使用。目前后端
没有执行完整的类型检查；特别是，`noreturn` 在语法上可以出现在任何允许类型
的位置。

## 表达式与优先级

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

优先级从低到高如下：

| 层级 | 运算符 | 结合性 |
| --- | --- | --- |
| 赋值 | `=` | 右结合 |
| 逻辑或 | `\|\|` | 左结合 |
| 逻辑与 | `&&` | 左结合 |
| 相等性 | `==`、`!=` | 左结合 |
| 关系 | `>`、`>=`、`<`、`<=` | 左结合 |
| 加法 | `+`、`-` | 左结合 |
| 乘法 | `*`、`/`、`%` | 左结合 |
| 一元 | 前缀 `-`、`!`、`+` | 右结合 |
| 后缀 | `.method(args)` | 左结合 |

表达式补充说明：

- 函数调用写作 `name(args)`。只有当被调用者是标识符时才会识别为调用；任意
  带括号的表达式不能直接作为被调用者。
- 方法调用是后缀形式：`receiver.method(args)`。调用可以链式书写。当前后端
  只实现了 `string.concat(string)`；其他方法名会在后端报错。
- `+` 只用于数值运算。字符串拼接使用方法形式：

  ```cnone
  String s = "Hello, ";
  s.concat("world");
  print(s);
  ```

  `s.concat(x)` 会原地修改 `s` 所引用的字符串对象，并产生同一个字符串。字符串
  比较运算符目前不支持。
- `%` 会被解析为运算符，但目标 VM 没有取模指令，因此后端目前会拒绝它。
- 生成代码要求赋值目标必须是标识符。解析器允许左侧为任意表达式，但后端会对
  非标识符目标报错。
- 一元 `+` 会被接受，但不产生任何效果。

## 词法结构

### 空白与注释

空白包括空格、制表符、回车、换行和换页符，在字面量之外会被忽略。

注释包括 `// ...` 行注释和 `/* ... */` 块注释，由预处理器移除。块注释不支持
嵌套。字符串或字符字面量中的注释标记会被当作普通数据。

### 标识符与关键字

```
IDENT       ::= [a-zA-Z_][0-9a-zA-Z_]*
```

保留字如下：

```
function  if  var  while  else
int  char  float  string  String  noreturn  Noreturn
```

`print` 不是关键字；它是普通标识符，在运行时解析为 VM 内置函数。

### 字面量

```
INTEGER     ::= [0-9]+
FLOAT       ::= [0-9]+ "." [0-9]+
```

词法分析器将整数字面量解析为 `i64`。浮点字面量必须同时包含整数部分和小数
部分；不接受指数记法，也不接受 `.5` 或 `1.` 这类形式。

字符串字面量使用双引号：

```
STRING      ::= '"' { escaped_character | ordinary_character } '"'
```

字符串字面量中不允许直接出现换行。反斜杠转义目前支持 `\n`、`\r`、`\t`、
`\0`、`\\`、`\"` 和 `\'`。未知转义序列会导致词法错误。

字符字面量是在单引号之间放一个字符：

```
CHAR        ::= "'" character "'"
```

字符字面量目前不支持转义序列；例如当前词法分析器不会把 `'\n'` 视为合法的
字符字面量。（字符串字面量支持转义。）

### 运算符与标点

```
; , . ( ) { }
+ - * / % =
== != ! && || > >= < <=
```

### 输入结束

词法分析器会在末尾追加一个 `EOF` 记号。解析器在 `EOF` 处停止。

## 预处理

预处理在词法分析之前运行，负责移除注释并处理 `@import` 指令。目前只支持
`@import`；`#` 开头的指令以及其他 `@` 指令都会被拒绝。

```
@import <path>
@import "path"
@import path
@import stdlib
```

说明：

- 接受 `@import <path>`、`@import "path"`、`@import 'path'` 以及裸路径。被导入
  的文件会递归预处理，并在导入位置内联展开。
- 相对路径优先相对于导入它的文件所在目录解析，然后相对于当前工作目录解析。
- `@import stdlib` 选择内置标准库目标。VM 本身以原生方式提供标准库，因此目前
  没有额外的 cnone 标准库源码需要内联。
- 同一个规范化文件被重复导入时会被忽略；这也可以避免导入循环。
- 注释在导入处理之前移除；字符串或字符字面量中的注释标记会作为普通数据保留。

## 示例

下面是一个使用函数、控制流、数值运算和字符串的合法程序：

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

只包含顶层语句的程序也会被接受，并且不需要 `main` 函数即可运行：

```cnone
int value = 1;
value = value + 2;
print(value);
```

## 当前语义限制

这些限制不属于语法本身，但会影响一个已被接受的程序能否成功编译：

- 函数调用不产生值；目前没有 `return` 语句。
- `print(x)` 会打印值，然后输出一个换行。
- 字符串方法目前只实现了 `string.concat(string)`。
- 字符串的 `+` 会被拒绝；字符串比较也会被拒绝。
- 目标 VM 没有取模指令，因此 `%` 会被拒绝。
- 变量使用共享的 VM 堆，但语句块和分支会引入词法作用域。字符串变量使用引用
  计数，在作用域结束时释放；全局字符串在程序结束时释放。
- 函数参数和局部变量使用共享的堆槽，因此递归调用和可重入调用需要额外的
  约定。
