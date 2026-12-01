# bc0

`bc0` 是用 Rust 编写的现代化 POSIX `bc`（Basic Calculator）重写版本。它在完整兼容 POSIX `bc` 语法与计算语义的基础上，提供开箱即用的小数精度（默认 `scale = 5`）、高精度内嵌科学/统计/金融函数，以及不进入全屏的现代 Inline TUI 交互体验。

## 特性亮点

- **完全兼容 POSIX `bc` 语法**：支持任意精度十进制计算、延迟 `ibase` 进制解析、`obase` 多进制输出、`auto` 动态作用域、标量/数组/函数三套独立命名空间、递归函数、稀疏数组与控制流，并兼容常用 GNU `bc` 扩展（可通过 `--posix` 切换严格模式）。
- **默认 `scale = 5`**：告别传统 `bc` 默认整数截断，日常小数运算开箱即用（也支持 `-s/--scale`、`--standard`、`-l` 覆盖）。
- **内嵌科学、统计与金融计算函数**：全部基于高精度十进制大数引擎与内部保护位计算，避免二进制浮点误差，无需额外参数即可直接调用。
- **现代非全屏 Inline TUI**：基于 `ratatui` 的 `Viewport::Inline` 构建，**不进入 Alternate Screen（不全屏）**，计算记录直接写入终端原生滚屏区，保留终端滚动、选中复制与上下文；在管道/脚本模式下自动退化为无 ANSI 控制符的纯净 CLI 输出。
- **丰富的交互能力**：
  - `↑` / `↓` 切换历史命令（保留草稿，多行编辑边界自动切换）。
  - `Tab` 词法感知补全（变量名、数组、自定义函数、内嵌函数、关键字、元命令，附带变量值预览与函数签名）。
  - `Ctrl+R` / `:history` 运行历史（含结果）模糊搜索界面，支持按表达式或结果检索，一键回填表达式或插入历史结果。
  - `Ctrl+V` / `Alt+V` / `F2` / `:vars` 查看当次启动后内存中全部变量、稀疏数组、自定义函数及内置寄存器的类型与值。

## 安装与构建

需要 Rust 工具链（支持 Edition 2024，如 Rust 1.85+）：

```bash
# 克隆或进入项目目录后编译运行
cargo run

# 编译 Release 版本
cargo build --release
# 二进制位于 target/release/bc0

# 安装到本地 Cargo bin 目录
cargo install --path .
```

## 快速上手

### 1. 交互式 Inline TUI

直接运行 `bc0` 即可启动非全屏交互界面：

```text
>> 1 / 3
.33333
>> scale = 10
>> p = 1000000; r = 0.035 / 12
>> monthly = -pmt(r, 360, p)
>> monthly
4490.4468857856
>> monthly * 360 - p
616560.8788828160
──────────────────────────────────────────────────────────────────────
>> fv(0.05, 10, -1000█
[scale=10 | ibase=10 | obase=10 | vars:3]  Tab:补全  Ctrl+R:历史  Ctrl+V/Alt+V/F2:变量  Alt+F/F3:函数  F1:帮助
```

### 2. 管道与命令行批处理

非 TTY 环境下自动输出纯文本结果，可无缝融入 Unix 管道与脚本：

```bash
echo "1/3" | bc0
# .33333

bc0 -e "pi()" -e "compound(1000, 0.05, 12, 10)"
# 3.14159
# 1647.00949

# 执行脚本文件
bc0 script.bc

# 严格 POSIX 模式 + 标准 bc 默认 scale=0
echo "1/3" | bc0 --standard --posix
# 0
```

## 命令行选项

```text
Usage: bc0 [OPTIONS] [FILES]...

Arguments:
  [FILES]...                 依次执行的 bc 脚本文件

Options:
  -e, --eval <EXPR>          直接执行表达式并输出结果（可多次指定）
  -s, --scale <N>            设置初始小数位数（默认 5；传入 -l 且未指定 --scale 时为 20）
      --standard             使用标准 POSIX bc 默认精度（等价于 --scale 0）
  -l, --mathlib              兼容 POSIX -l 参数（默认 scale 设为 20）
      --posix                严格 POSIX 模式（禁用长标识符、else、&&、||、! 等 GNU 扩展）
      --no-tui               即使在 TTY 中也禁用 Inline TUI，使用纯行交互模式
      --history-file <PATH>  指定历史记录 JSONL 文件路径
      --no-history           禁用磁盘历史读写
  -h, --help                 查看帮助信息
  -V, --version              查看版本号
```

## 快捷键与元命令

在 Inline TUI 中可使用以下快捷键或 `:` 开头的元命令（与 POSIX `bc` 语法零冲突）：

| 快捷键 | 元命令 | 功能 |
| :--- | :--- | :--- |
| `Tab` | — | 自动补全变量名、数组、自定义/内嵌函数、关键字与元命令 |
| `↑` / `↓` | — | 切换历史命令（保留未提交草稿；多行时优先移动光标） |
| `Ctrl+R` | `:history [query]` | 打开运行历史（含结果）查询面板；`Enter` 填入表达式，`Ctrl+Y` 插入结果，`Tab` 切换当前会话/全部历史 |
| `Ctrl+V` / `Alt+V` / `F2` | `:vars [filter]` | 打开当次启动后内存变量与类型检视面板；`Space` 展开稀疏数组，`Enter` 插入变量名 |
| `Alt+F` / `F3` | `:funcs [cat]` | 浏览内嵌与用户函数目录（支持按 `posix`/`math`/`stats`/`fin`/`user` 分类筛选） |
| `F1` | `:help` | 打开快捷键与使用帮助 |
| `Shift+Enter` / `Alt+Enter` | — | 插入换行（未闭合代码块如 `define f(x) {` 回车会自动续行） |
| — | `:scale <N>` | 快捷设置默认小数位数 |
| — | `:reset` | 重置当前会话全部变量与自定义函数 |
| `Ctrl+C` | — | 清空当前输入行 |
| `Ctrl+D` | `:quit` / `quit` | 退出 `bc0` |

> 提示：`:vars --print` 与 `:history --print` 可将静态表格直接打印到终端滚屏区中，方便复制。

## 内嵌函数参考

### POSIX 核心与 `-l` 数学库（默认可用）

- 核心内置：`sqrt(x)`、`length(x)`、`scale(x)`
- `-l` 数学库：`s(x)` (sin)、`c(x)` (cos)、`a(x)` (atan)、`l(x)` (ln)、`e(x)` (exp)、`j(n, x)` (第一类 Bessel 函数)

### 科学计算与统计函数

| 分类 | 函数 |
| :--- | :--- |
| 常量 | `pi()`、`euler()` |
| 三角与角度 | `sin(x)`、`cos(x)`、`tan(x)`、`asin(x)`、`acos(x)`、`atan(x)`、`atan2(y, x)`、`deg(rad)`、`rad(deg)` |
| 双曲 | `sinh(x)`、`cosh(x)`、`tanh(x)` |
| 指数与对数 | `exp(x)`、`ln(x)`、`log10(x)`、`log2(x)`、`log(x, base)`、`pow(x, y)` |
| 取整与符号 | `abs(x)`、`floor(x)`、`ceil(x)`、`trunc(x)`、`round(x [, digits])`、`sign(x)` |
| 数论与组合 | `min(a, b)`、`max(a, b)`、`gcd(a, b)`、`lcm(a, b)`、`fact(n)`、`comb(n, k)`、`perm(n, k)` |
| 数组统计 | `sum(arr[], n)`、`mean(arr[], n)`、`median(arr[], n)`、`var(arr[], n)`、`stdev(arr[], n)`、`pvar(arr[], n)`、`pstdev(arr[], n)` |

### 金融计算函数

| 分类 | 函数 | 说明 |
| :--- | :--- | :--- |
| 货币时间价值 | `fv(rate, nper, pmt [, pv, type])` | 终值（`type`: `0` 期末 / `1` 期初） |
| | `pv(rate, nper, pmt [, fv, type])` | 现值 |
| | `pmt(rate, nper, pv [, fv, type])` | 等额本息每期还款额 |
| | `nper(rate, pmt, pv [, fv, type])` | 计算所需期数 |
| | `rate(nper, pmt, pv [, fv, type, guess])` | 求解每期隐含利率 |
| 贷款分摊 | `ipmt(rate, per, nper, pv [, fv, type])` | 第 `per` 期利息部分 |
| | `ppmt(rate, per, nper, pv [, fv, type])` | 第 `per` 期本金部分 |
| 投资与现金流 | `npv(rate, cf[], n)` | 净现值（`cf[0..n-1]`） |
| | `irr(cf[], n [, guess])` | 内部收益率 |
| | `cagr(begin, end, periods)` | 复合年均增长率 |
| | `roi(gain, cost)` | 投资回报率 |
| 复利与利率换算 | `compound(principal, rate, n, t)` | 复利终值 $P(1 + r/n)^{nt}$ |
| | `ear(nominal_rate, n)` | 名义利率转有效年利率 |
| | `apr(ear_rate, n)` | 有效年利率转名义利率 |
| 折旧 | `sln(cost, salvage, life)` | 直线法折旧 |
| | `ddb(cost, salvage, life, period [, factor])` | 双倍余额递减法折旧 |

## 开发与测试

```bash
# 运行全部单元测试、POSIX 差分测试、函数库测试与 Inline TUI 状态机测试
cargo test

# 运行 Clippy 静态检查
cargo clippy --all-targets -- -D warnings
```

更多需求背景与系统架构说明请参阅：

- [docs/bc0.md](docs/bc0.md) — 原始需求说明
- [docs/design.md](docs/design.md) — 系统架构与详细设计文档
