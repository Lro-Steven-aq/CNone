# CNone
一个简单的编译器及其语言。
我把注释处理放到了预处理

### 如何运行
1. 安装[Rust](https://rust-lang.org/)
   安装[Git](https://git-scm.com)
2. 先构建后端 [VMASM](https://github.com/Lro-Steven-aq/vmasm)：
   ```shell
   git clone https://github.com/Lro-Steven-aq/vmasm.git
   cargo build --release
   ```
3. 回到本目录，编译 cnone 程序（默认输出到同名的 `.ir` 文件）：
   ```shell
   cargo run --release -- tests/test.cnone -o tests/test.ir
   ```
4. 用 VMASM 运行生成的 IR：
   ```shell
   vm_runtime run tests/test.ir
   ```

### 后端
后端直接使用 `VMASM` 中的 `vm_core` 与 `vm_compiler`（见 `Cargo.toml` 的 path 依赖），
不再单独实现一套 IR。

- `main` 函数会被编译为入口模块（即 `-o` 指定的文件）。
- 其他函数会编译为 `<输出文件所在目录>/lib/<函数名>.ir`，供 VM 在 `call <函数名>` 时加载。
- cnone 的 `print(x)` 会生成 VM 的 `call print`，随后输出换行
  （内联 `push 10; call printch`，等价于 VM 的 `newline`）。
- 因此程序包含用户函数时，运行时需要设置 `VM_LIB_PATH`，或者从输出目录运行：
  ```shell
  VM_LIB_PATH=tests/lib ../vm/target/release/vm_runtime run tests/test.ir
  ```

### 导入
预处理阶段只支持 `@import` 指令：

```cnone
@import "lib/math.cnone"
@import <other.cnone>
@import stdlib
```

- 路径可以是裸路径、单引号/双引号或尖括号形式；被导入文件会递归预处理并
  内联到导入位置。
- 相对路径优先相对于导入它的文件所在目录解析，然后相对于当前工作目录解析。
- 重复导入同一个规范化文件会被忽略，同时避免导入循环。
- `@import stdlib` 表示内置标准库；VM 已原生提供标准库函数，因此目前不会
  内联额外的 cnone 源码。
- `#include`、`#define`、`#ifdef` 等 `#` 指令不再支持。

### 字符串
类型名 `string` 与 `String` 等价，字符串字面量使用双引号并支持常见转义
（`\n`、`\r`、`\t`、`\0`、`\\`、`\"`、`\'`）：

```cnone
function main() Noreturn {
    String s = "Hello, ";
    s.concat("world");
    print(s);
}
```

字符串是 VM 堆对象；`s.concat(x)` 会调用 VM 的 `std/string/concat`，原地修改
`s` 指向的字符串并返回该字符串。`+` 只用于数值运算，字符串不能使用 `+`。
当前 VM 的 concat 会修改左侧字符串对象，因此两个变量共享同一个字符串时，
对其中一个做 `concat` 也会影响另一个。字符串比较（`==`、`<` 等）暂不支持。

字符串使用引用计数管理：`NEW` 分配字符串时会在相邻堆槽写入引用计数；读取变量、
赋值、`concat` 和函数参数传递都会维护计数。变量离开其词法作用域时会减少计数，
计数归零时释放对象——这包括普通语句块结束、`while` 每次迭代结束、函数返回、
`main` 结束，以及程序结束时释放全局字符串。被多个变量或参数共享的字符串会保留
到最后一个引用离开作用域。

语句块会引入新的词法作用域：局部变量从声明处开始可见，离开块后不能继续访问。
函数参数也属于函数体作用域，在函数返回时释放。顶层全局变量在整个程序中可见，
并在顶层语句和函数执行前预先初始化（数值为 0，字符串为空字符串）。

当前限制：cnone 还没有返回值；VM 没有取模指令，因此 `%` 尚不支持；
函数参数/局部变量共享 VM 的堆槽，递归调用会覆盖这些槽并破坏引用计数清理；
引用计数只管理由 cnone 创建的字符串。

## 开发文档 [docs/dev](docs/dev/index.md)