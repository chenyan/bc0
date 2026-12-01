# bc0 系统设计文档

## 1. 概述与设计目标

`bc0` 是使用 **Rust (Edition 2024)** 编写的现代化 POSIX `bc`（Basic Calculator）重写版本。它在严格兼容 POSIX `bc` 语言语法与计算语义的基础上，解决了传统 `bc` 交互体验简陋、默认整数截断、缺乏现代科学/金融函数以及无法检视运行时状态等痛点。

### 1.1 核心需求对照

| 需求项 | 设计方案 |
| :--- | :--- |
| 完全兼容 `bc` 语法 | 手写 Lexer + Pratt Parser + 树遍历求值器，完整覆盖 POSIX `bc` 语法（含动态作用域、稀疏数组、`ibase`/`obase` 延迟解析、独立命名空间），兼容常用 GNU 扩展并提供 `--posix` 严格模式 |
| 默认 `scale = 5` | 解释器启动时内置寄存器 `scale` 默认初始化为 `5`（支持 `--scale N` 或 `--standard` 覆盖为 `0`） |
| 内嵌科学/金融计算函数 | 基于任意精度十进制内核内置 POSIX `-l` 数学库、扩展科学/统计函数与金融计算函数（TVM、NPV/IRR、复利、折旧等），无需手动加载 `-l` |
| 现代 TUI 框架（不进入全屏） | 采用 `ratatui` 的 `Viewport::Inline` + `Terminal::insert_before()` 模式，保留终端原生滚屏与复制体验，按需在底部内联展开交互面板 |
| 运行历史（含结果）查询界面 | 内联可搜索的历史浏览器（`Ctrl+R` / `:history`），展示表达式、计算结果、时间及 `scale` 上下文，支持实时模糊搜索与表达式/结果回填 |
| 列出内存中全部变量的类型和值 | 运行时维护符号与内存追踪表，支持通过 `Alt+V` / `:vars` 查看本次启动后所有标量、数组、内置变量与自定义函数的类型、维度及当前值 |
| 补全功能（变量名、函数名） | 词法感知补全引擎，支持内存变量、数组、内嵌/自定义函数、关键字及元命令的前缀与模糊补全，附带函数签名与变量值预览 |
| 上下键切换历史命令 | 编辑器支持 `↑`/`↓` 历史导航、多行边界自动切换、草稿保留与持久化存储 |

### 1.2 运行模式自适应

`bc0` 同时兼顾**交互式终端体验**与 **Unix 管道/脚本兼容性**：

- **交互模式（Inline TUI）**：当 `stdin` 与 `stdout` 均为 TTY 且未指定批处理脚本/表达式参数时启动。
- **批处理/管道模式（Plain CLI）**：当检测到重定向输入（如 `echo "1/3" | bc0`）、文件参数（`bc0 calc.bc`）或 `-e` 参数时，自动跳过 TUI 初始化，直接输出纯净的计算结果，不产生任何 ANSI 控制序列。

---

## 2. 整体系统架构

```mermaid
flowchart TD
    User["终端用户 / 管道 / 脚本文件"] --> CLI["CLI 入口与模式分发 (cli)"]

    CLI -->|"TTY 交互模式"| TUI["Inline TUI 层 (tui)"]
    CLI -->|"管道 / 文件模式"| Batch["批处理执行器 (batch)"]

    subgraph TUI_Layer["Inline TUI 交互层 (ratatui Inline Viewport)"]
        Editor["多行表达式编辑器 + 语法高亮"]
        CompUI["补全弹窗 (Completion Popup)"]
        HistUI["历史查询面板 (History Explorer)"]
        VarUI["内存变量检视面板 (Variables Inspector)"]
    end

    TUI --> TUI_Layer
    TUI_Layer --> Engine["bc0 语言与计算引擎 (engine)"]
    Batch --> Engine

    subgraph Core_Engine["核心引擎层"]
        Lexer["词法分析器 (lexer)"]
        Parser["语法分析器 (parser)"]
        Eval["求值器与控制流 (eval)"]
        Env["运行时环境与动态作用域 (env)"]
        Stdlib["内嵌函数库: POSIX / 科学 / 金融 (stdlib)"]
        Num["任意精度十进制内核 (number)"]
    end

    Engine --> Lexer --> Parser --> Eval
    Eval <--> Env
    Eval --> Stdlib
    Eval --> Num
    Stdlib --> Num

    Env -->|"内存快照"| VarUI
    Env -->|"符号表"| CompUI
    Stdlib -->|"函数签名索引"| CompUI
    TUI_Layer <-->|"JSONL 持久化"| HistStore["历史存储 (history)"]
```

### 2.1 模块目录规划

```text
src/
├── main.rs                  # 入口：CLI 解析、TTY 检测、模式分发
├── cli.rs                   # 命令行参数定义 (clap)
├── error.rs                 # 统一错误类型 (词法/语法/运行时/数学域错误)
├── number/
│   ├── mod.rs               # BcNum 核心类型与精度/截断规则
│   ├── ops.rs               # 四则运算、取模、整幂、sqrt
│   └── radix.rs             # ibase (2..=16) 解析与 obase (2..=N) 格式化
├── lang/
│   ├── token.rs             # Token 定义与 Span 位置信息
│   ├── lexer.rs             # 词法分析器 (含续行、注释、原始数字串保留)
│   ├── ast.rs               # AST 节点定义
│   └── parser.rs            # 递归下降 + Pratt Parser、不完整输入判定
├── runtime/
│   ├── mod.rs               # Engine 对外门面 (eval_str / inspect / interrupt)
│   ├── env.rs               # 变量栈 (动态作用域)、稀疏数组、特殊寄存器、变量元数据
│   ├── eval.rs              # AST 求值器与信号中断检查
│   └── value.rs             # 运行时值类型与展示格式化
├── stdlib/
│   ├── mod.rs               # 内置函数注册表、元数据 (签名/分类/说明) 与分发
│   ├── posix.rs             # length, scale, sqrt, s, c, a, l, e, j
│   ├── scientific.rs        # 常用三角、双曲、对数、组合、取整与数组统计函数
│   └── financial.rs         # TVM, NPV, IRR, 复利, 利率换算, 贷款分期与折旧
├── history/
│   ├── mod.rs               # 历史记录数据结构 (含结果)、内存索引与模糊搜索
│   └── store.rs             # JSONL 持久化读写
└── tui/
    ├── mod.rs               # Inline Viewport 事件循环与 insert_before 历史固化
    ├── state.rs             # UI 状态机 (Normal / Completion / HistorySearch / VarInspector)
    ├── editor.rs            # 多行编辑器、光标管理、语法高亮、上下键历史导航
    ├── completion.rs        # 补全引擎与弹窗渲染
    ├── history_panel.rs     # 历史（含结果）查询交互界面
    ├── vars_panel.rs        # 内存变量与类型检视界面
    └── meta.rs              # REPL 元命令解析 (:vars, :history, :funcs, :reset, :help)
```

---

## 3. 语言兼容与任意精度计算内核

### 3.1 任意精度十进制数值模型 (`BcNum`)

金融计算与 POSIX `bc` 语义均要求**严格的十进制精确表示**，不能使用 IEEE 754 二进制浮点数（`f64`）。

```rust
pub struct BcNum {
    /// 未缩放的有符号大整数，真实值 = unscaled * 10^(-scale)
    unscaled: BigInt,
    /// 小数位数；必须显式保留尾随零，因为 POSIX 要求 scale(1.00) == 2
    scale: usize,
}
```

#### POSIX `scale` 传播与截断规则

严格遵循 IEEE Std 1003.1 (`bc`) 规范（默认除法采用**向零截断**，而非四舍五入）：

| 运算 | 结果的 `scale` 规则 | 说明 |
| :--- | :--- | :--- |
| `a + b`, `a - b` | $\max(s_a, s_b)$ | 对齐较小 `scale` 补零后相加减 |
| `a * b` | $\min(s_a + s_b,\ \max(\text{scale}, s_a, s_b))$ | 超出部分向零截断 |
| `a / b` | $\text{scale}$ | 全局 `scale` 决定精度；除数为 `0` 报运行时错误 |
| `a % b` | $\max(\text{scale} + s_b,\ s_a)$ | 定义为 `a - (a / b) * b`（基于当前 `scale` 的除法商） |
| `a ^ b` ($b \ge 0$) | $\min(s_a \cdot \lfloor b \rfloor,\ \max(\text{scale}, s_a))$ | 指数 `b` 向零截断为整数（带小数部分时给出非阻断提示或严格遵循 POSIX 截断） |
| `a ^ b` ($b < 0$) | $\text{scale}$ | 等价于 `1 / (a ^ |b|)`，精度由全局 `scale` 决定 |
| `sqrt(a)` | $\max(\text{scale}, s_a)$ | 牛顿迭代求平方根，负数报数学域错误 |
| `length(a)` | `0` | 返回 `a` 的有效十进制总位数（`0.00` 的 `length` 遵循 POSIX 特殊规则） |
| `scale(a)` | `0` | 返回 `a` 的小数位数 `a.scale` |

### 3.2 POSIX `bc` 关键语法与语义难点处理

在重写 `bc` 时，以下 6 个规范细节必须在架构层直接解决：

1. **数字字面量的延迟进制解析（核心难点）**
   - 在 POSIX `bc` 中，`ibase` 可以在函数定义之后、循环内部动态改变，因此词法阶段**不能**将数字转成数值。
   - Lexer 仅扫描匹配 `[0-9A-F]+(\.[0-9A-F]*)?|\.[0-9A-F]+` 的原始字符串并生成 `Token::Number(String)`；在求值期读取当前 `env.ibase` 后再逐位转换。
   - 遵循 POSIX 单字符大数规则：即使 `ibase = 10`，单字符大写数字 `A`–`F` 仍合法并分别表示 `10`–`15`（使得 `ibase = 16; ibase = A` 能够切回十进制）。
   - 多位数字中某一位 $\ge \text{ibase}$ 时，按 POSIX 规则钳位为 `ibase - 1`。

2. **三个独立的命名空间**
   - 在 `bc` 中，标量 `x`、数组 `x[]`、函数 `x()` 互不冲突，可以同时存在。
   - `Env` 必须维护三个独立的符号表：`scalars`、`arrays`、`functions`。

3. **动态作用域（Dynamic Scoping）**
   - POSIX `bc` 中，函数参数与 `auto` 声明的局部变量采用**动态作用域**（而非词法作用域）：函数调用时将形参和 `auto` 变量压入对应变量名的栈顶，函数体内调用的子函数可以看到该栈顶值，返回时弹出恢复旧值。
   - 实现结构：
     ```rust
     pub struct Env {
         /// 每个标量名维护一个值栈；栈底为全局值，栈顶为当前活跃值
         scalars: HashMap<String, Vec<ScalarEntry>>,
         /// 每个数组名维护一个稀疏映射栈
         arrays: HashMap<String, Vec<ArrayEntry>>,
         /// 用户自定义函数表
         user_functions: HashMap<String, UserFunction>,
         /// 内置特殊寄存器
         scale: usize,   // 默认 5
         ibase: u32,     // 默认 10，范围 2..=16
         obase: u32,     // 默认 10，范围 >= 2
         last: BcNum,    // 上一次顶级表达式求值结果 (`.` / `last`)
     }
     ```

4. **完整的语法覆盖与 GNU 扩展兼容**
   - **POSIX 必选**：注释 `/* ... */`、字符串字面量输出、关系运算符（`<, <=, >, >=, ==, !=`）、自增自减（`++x`, `x++`, `--x`, `x--`）、复合赋值（`+=, -=, *=, /=, %=, ^=`）、`if`、`while`、`for`、`break`、`quit`、`define ... auto ... return`、反斜杠续行、换行/分号语句分隔。
   - **GNU 常用扩展（默认开启，`--posix` 禁用）**：
     - 小写长标识符 `[a-z][a-z0-9_]*`（提升日常计算与金融公式可读性）
     - `else` 分支、`continue`、`print` 语句、`#` 单行注释
     - 逻辑运算符 `&&`、`||`、`!`（短路求值）
     - `last` 或 `.` 引用上一次结果
     - 按引用传递数组 `*arr[]`
     - `void` 函数与无表达式 `return`

5. **多行不完整输入检测**
   - 交互模式下，用户输入 `define f(x) {` 或 `if (x > 0) {` 按回车时，Parser 返回 `ParseError::Incomplete`，TUI 自动进入多行续行状态（提示符切换为 `... `），待括号/代码块闭合后再统一求值。

6. **大数计算可中断性**
   - `Engine` 持有 `Arc<AtomicBool>` 取消令牌。在循环体、`pow`、高精度泰勒级数迭代及大数除法中周期性检查该标志。交互模式下按下 `Ctrl+C` 立即中止当前运算并回滚未完成的局部栈帧，不退出 `bc0` 进程。

---

## 4. 内嵌函数库设计 (`stdlib`)

得益于 `bc` 中变量与函数的独立命名空间，内嵌函数名（如 `sin(x)`、`fv(...)`）不会占用同名标量变量。所有内嵌函数均通过统一的 `BuiltinFn` 元数据注册，供求值器分发、补全系统提示和 `:funcs` 文档查询共享：

```rust
pub struct BuiltinMeta {
    pub name: &'static str,
    pub category: FnCategory,        // Posix | Math | Stats | Financial
    pub signature: &'static str,     // 如 "pmt(rate, nper, pv [, fv, type])"
    pub min_args: usize,
    pub max_args: usize,
    pub summary: &'static str,       // 中文简明说明，用于补全弹窗与帮助面板
}
```

> **精度保证策略**：所有超越函数与迭代求解函数均在内部提升工作精度（`work_scale = current_scale + guard_digits`，通常额外增加 10–16 位保护位），完成计算后再按当前 `scale` 规整输出，避免中间舍入误差累积。

### 4.1 POSIX 标准与 `-l` 数学函数（默认即用）

无需传入 `-l` 参数即可直接调用：

| 函数 | 含义 | 实现算法 |
| :--- | :--- | :--- |
| `length(x)` / `scale(x)` / `sqrt(x)` | POSIX 核心内置 | 元数据读取 / 牛顿迭代 |
| `s(x)` / `c(x)` | 正弦 $\sin(x)$ / 余弦 $\cos(x)$（弧度） | 模 $2\pi$ 区间规约 + 泰勒级数 |
| `a(x)` | 反正切 $\arctan(x)$ | 半角公式规约至 $\|x\| < 0.2$ + 泰勒级数 |
| `l(x)` | 自然对数 $\ln(x)$ | 规约至 $[0.5, 2]$ + $\operatorname{artanh}$ 级数加速收敛 |
| `e(x)` | 自然指数 $e^x$ | 缩放 $x / 2^k$ + 泰勒级数 + 重复平方 |
| `j(n, x)` | 第一类 Bessel 函数 $J_n(x)$ | 幂级数展开（含保护位与大 $x$ 渐近处理） |

### 4.2 扩展科学计算与统计函数

#### 数学常量与常用初等函数

| 分类 | 函数签名 | 说明 |
| :--- | :--- | :--- |
| 常量 | `pi()`, `euler()` | 按当前 `scale` 动态计算高精度 $\pi$（Chudnovsky/Machin 公式缓存）与 $e$ |
| 三角 | `sin(x)`, `cos(x)`, `tan(x)`, `asin(x)`, `acos(x)`, `atan(x)`, `atan2(y, x)` | 弧度制三角与反三角函数 |
| 角度换算 | `deg(rad)`, `rad(deg)` | 弧度与角度互转 |
| 双曲 | `sinh(x)`, `cosh(x)`, `tanh(x)` | 双曲正弦/余弦/正切 |
| 指数对数 | `exp(x)`, `ln(x)`, `log10(x)`, `log2(x)`, `log(x, base)`, `pow(x, y)` | 支持实数幂 $x^y = e^{y\ln x}$ |
| 取整与符号 | `abs(x)`, `floor(x)`, `ceil(x)`, `trunc(x)`, `round(x [, digits])`, `sign(x)` | 精确十进制四舍五入与取整 |
| 数论与组合 | `min(a, b)`, `max(a, b)`, `gcd(a, b)`, `lcm(a, b)`, `fact(n)`, `comb(n, k)`, `perm(n, k)` | 大整数精确组合计数 |

#### 数组统计函数（支持 `bc` 数组参数）

| 函数签名 | 说明 |
| :--- | :--- |
| `sum(arr[], n)` | 求数组 `arr[0..n-1]` 的和 |
| `mean(arr[], n)` | 算术平均数 |
| `median(arr[], n)` | 中位数 |
| `var(arr[], n)` / `stdev(arr[], n)` | 样本方差与样本标准差 |
| `pvar(arr[], n)` / `pstdev(arr[], n)` | 总体方差与总体标准差 |

### 4.3 金融计算函数

依托十进制大数内核，确保利率、折现与本息分摊计算精确无浮点漂移。可选参数通过内置函数分发层的 `[min_args, max_args]` 支持：

| 分类 | 函数签名 | 说明 |
| :--- | :--- | :--- |
| 货币时间价值 (TVM) | `fv(rate, nper, pmt [, pv, type])` | 终值；`type`: `0`=期末支付（默认），`1`=期初支付 |
| | `pv(rate, nper, pmt [, fv, type])` | 现值 |
| | `pmt(rate, nper, pv [, fv, type])` | 等额本息每期现金流/月供 |
| | `nper(rate, pmt, pv [, fv, type])` | 计算达到目标所需期数 |
| | `rate(nper, pmt, pv [, fv, type, guess])` | 求解隐含利率（牛顿-拉夫逊法 + 二分法回退） |
| 贷款分摊 | `ipmt(rate, per, nper, pv [, fv, type])` | 第 `per` 期的利息部分 |
| | `ppmt(rate, per, nper, pv [, fv, type])` | 第 `per` 期的本金部分 |
| 投资与现金流 | `npv(rate, cf[], n)` | 净现值（`cf[0]` 为期初现金流或按约定折现，文档中明确 `cf[0]` 为第 0 期现金流，与金融习惯一致，另提供 `xnpv` 扩展预留） |
| | `irr(cf[], n [, guess])` | 内部收益率（支持收敛失败时清晰报错） |
| | `cagr(begin, end, periods)` | 复合年均增长率 $(\text{end}/\text{begin})^{1/\text{periods}} - 1$ |
| | `roi(gain, cost)` | 投资回报率 $(\text{gain} - \text{cost}) / \text{cost}$ |
| 复利与利率换算 | `compound(principal, rate, n, t)` | 复利终值 $P (1 + r/n)^{nt}$ |
| | `ear(nominal_rate, n)` | 名义利率转有效年利率 $(1 + r/n)^n - 1$ |
| | `apr(ear_rate, n)` | 有效年利率转名义利率 $n((1 + \text{ear})^{1/n} - 1)$ |
| 折旧 | `sln(cost, salvage, life)` | 直线法折旧 |
| | `ddb(cost, salvage, life, period [, factor])` | 双倍余额递减法折旧（默认 `factor = 2`） |

---

## 5. 现代 Inline TUI 交互层设计 (`tui`)

### 5.1 框架选型：`ratatui` (`Viewport::Inline`) + `crossterm`

为满足**“使用现代 TUI 框架（不进入全屏）”**并同时提供**历史查询界面、内存变量表格和补全浮层**：

- **不启用 Alternate Screen**：严禁调用 `EnterAlternateScreen`，避免清屏和破坏终端上下文。
- **Inline Viewport 动态高度**：使用 `ratatui::Terminal::with_options(backend, TerminalOptions { viewport: Viewport::Inline(height) })`。
  - 默认状态仅占用底部的 **2–3 行**（输入行 + 轻量状态栏）。
  - 打开补全弹窗、历史查询面板或变量检视面板时，动态调整 Inline 区域高度（如 8–14 行，不超过终端高度的 50%），关闭面板后立即收回并清理多余行。
- **执行记录固化到终端原生滚屏**：每次计算完成后，通过 `terminal.insert_before()` 将带轻度着色的输入表达式和计算结果写入 Inline Viewport 上方的终端主缓冲区：
  - 用户可直接用鼠标选中复制计算结果；
  - 向上滚动终端即可查看完整计算过程；
  - 退出 `bc0` 后所有计算记录保留在终端屏幕上。

### 5.2 界面布局原型

#### (1) 默认内联状态（紧凑 2 行）

```text
bc0> p = 1000000; r = 0.035 / 12
bc0> monthly = -pmt(r, 360, p)
  => 4490.44688
bc0> monthly * 360 - p
  => 616560.87680
──────────────────────────────────────────────────────────────────────
bc0> fv(0.05, 10, -1000█
[scale=5 | ibase=10 | obase=10 | vars:3]   Tab:补全  Ctrl+R:历史  Alt+V:变量
```

#### (2) 补全弹窗展开状态（内联浮层）

```text
bc0> pm█
┌─ Completion (3) ────────────────────────────────────────────────────┐
│ > pmt     [fin]  pmt(rate, nper, pv [, fv, type])   每期等额还款额  │
│   ppmt    [fin]  ppmt(rate, per, nper, pv)          指定期本金部分  │
│   p       [var]  Scalar = 1000000                                   │
└─────────────────────────────────────────────────────────────────────┘
[scale=5 | ibase=10 | obase=10 | vars:3]   ↑↓:选择  Tab/Enter:确认  Esc:取消
```

#### (3) 运行历史（含结果）查询界面（`Ctrl+R` 或 `:history`）

```text
┌─ History Explorer ── Search: pmt█ ───────────────── [2 / 48 matches]┐
│  #   │ Expression                     │ Result          │ Ctx       │
│> #12 │ monthly = -pmt(r, 360, p)      │ 4490.44688      │ s=5 14:21 │
│  #07 │ -pmt(0.042/12, 240, 500000)    │ 3082.87429      │ s=5 14:15 │
├─────────────────────────────────────────────────────────────────────┤
│ Preview: monthly = -pmt(r, 360, p)                                  │
│ Result : 4490.44688                                                 │
└─────────────────────────────────────────────────────────────────────┘
 Enter:填入表达式  Ctrl+Y:插入结果  Ctrl+A:复制结果  Tab:切换本次/全部  Esc:关闭
```

#### (4) 内存变量检视界面（`Alt+V` 或 `:vars`）

```text
┌─ Memory Variables (Current Session) ── Filter: █ ── [Tab: All/Vars/Fns]┐
│ Name     │ Kind      │ Meta       │ Value                              │
│> monthly │ Scalar    │ scale=5    │ 4490.44688                         │
│  p       │ Scalar    │ scale=0    │ 1000000                            │
│  r       │ Scalar    │ scale=5    │ .00291                             │
│  cf[]    │ Array     │ len=4      │ [0]=-1000, [1]=300, [2]=400, ...   │
│  tax()   │ Function  │ user(1)    │ define tax(x) { return x * 0.13 }  │
├──────────┴───────────┴────────────┴────────────────────────────────────┤
│ Builtins: scale=5  ibase=10  obase=10  last=616560.87680               │
└────────────────────────────────────────────────────────────────────────┘
 Enter:插入变量名  Space:展开数组详情  Esc:关闭
```

### 5.3 核心交互特性详细设计

#### 1. 运行历史（含结果）管理与查询
- **数据结构**：
  ```rust
  pub struct HistoryEntry {
      pub id: u64,
      pub session_id: String,
      pub timestamp: i64,          // Unix 秒级时间戳
      pub expression: String,      // 原始输入（支持多行）
      pub result: Option<String>,  // 计算结果（纯赋值/函数定义无输出时为 None）
      pub error: Option<String>,   // 若执行出错，记录错误摘要
      pub scale: usize,
      pub ibase: u32,
      pub obase: u32,
  }
  ```
- **持久化**：以追加写入的 JSONL 格式保存在标准数据目录（macOS/Linux 遵循 `directories` 规范，如 `~/.local/share/bc0/history.jsonl`），支持 `--no-history` 或 `--history-file <PATH>` 配置。
- **查询能力**：
  - 同时匹配 `expression` 与 `result` 字段（支持按结果反查当初的计算公式）。
  - 支持在「仅本次会话」与「全部持久化历史」之间一键切换。
  - 选中历史项后：`Enter` 将表达式填入输入框；`Ctrl+Y` 直接将该条历史的计算结果插入光标位置。

#### 2. 内存变量检视（当次启动后的全部变量）
- **追踪范围**：记录当次启动后在运行时内存中分配或修改的所有用户态实体，并独立汇总内置特殊寄存器：
  - **标量变量 (`Scalar`)**：展示变量名、`scale`、有效位数 `length` 与当前格式化值。
  - **数组变量 (`Array`)**：展示变量名（标注 `[]`）、已赋值元素个数、最大下标及前若干项预览；在面板中按 `Space` 可展开查看全部非零/已赋值稀疏索引项。
  - **用户自定义函数 (`Function`)**：展示函数名、参数列表与定义摘要。
  - **内置寄存器 (`Builtin`)**：单独在面板底部状态条展示 `scale`、`ibase`、`obase`、`last`。
- **双使用形态**：
  - 交互面板：`Alt+V` 打开可筛选、可展开数组、可一键插入变量名的内联面板。
  - 静态快照输出：输入 `:vars` 可选择直接打开面板，或 `:vars --print` 将表格打印固化到终端输出流中以便复制。

#### 3. 补全引擎（变量名、函数名）
- **词法上下文识别**：从光标位置向左扫描当前正在输入的标识符前缀（识别普通标识符与行首 `:` 元命令前缀），忽略字符串字面量与注释内部。
- **候选源与排序优先级**：
  1. **本次会话内存变量与数组**（标量标注 `[var]` 及当前值；数组标注 `[arr]`，确认补全时生成 `name[`）
  2. **用户自定义函数**（标注 `[user]` 及参数列表，确认时生成 `name(`）
  3. **内嵌科学/金融/POSIX 函数**（标注 `[posix]`/`[math]`/`[stats]`/`[fin]`、完整签名与简述，确认时自动补齐 `(`，零参函数如 `pi()` 直接补齐 `()`）
  4. **`bc` 语言关键字与特殊寄存器**（`scale`, `ibase`, `obase`, `define`, `auto`, `if`, `else`, `while`, `for`, `return`, `last`, `quit` 等）
  5. **REPL 元命令**（仅在行首以 `:` 开头时触发）
- **匹配算法**：优先前缀精确匹配，其次子序列模糊匹配（使用 `nucleo-matcher`），按键输入时增量刷新候选列表。

#### 4. 上下键历史命令切换与编辑体验
- **基本导航**：`↑`（上一条历史）、`↓`（下一条历史）。
- **草稿保留**：在最新输入行键入未提交的表达式后，按 `↑` 浏览历史，再按 `↓` 回到最底部时自动恢复刚才的草稿内容。
- **多行编辑兼容**：当输入框处于多行模式（如编写 `define` 函数）时，`↑`/`↓` 优先在文本行间移动光标；仅当光标位于第一行按 `↑` 或最后一行按 `↓` 时触发历史切换。
- **快捷编辑键**：支持常见 Readline/Emacs 键位（`Ctrl+A`/`Ctrl+E` 行首行尾、`Ctrl+W` 删词、`Ctrl+U` 清空至行首、`Ctrl+L` 刷屏、`Ctrl+C` 清空当前行或中断长计算、`Ctrl+D` 空行退出）。

### 5.4 REPL 元命令体系

在 POSIX `bc` 语法中，`:` 不是合法语句的起始 Token，因此以 `:` 开头的元命令与 `bc` 语法零冲突：

| 命令 | 快捷键 | 功能 |
| :--- | :--- | :--- |
| `:history [query]` | `Ctrl+R` | 打开运行历史（含结果）查询界面，可选带初始过滤词 |
| `:vars [filter]` | `Alt+V` | 打开当次会话内存变量与类型检视面板 |
| `:funcs [posix\|math\|stats\|fin\|user]` | `Alt+F` | 浏览内置与自定义函数列表、参数签名及说明 |
| `:scale <N>` | — | 快捷设置默认小数位数（等价于 `scale = N`） |
| `:reset` | — | 清空当次会话全部用户变量、数组与自定义函数，恢复 `scale = 5` |
| `:help` | `F1` | 查看快捷键与内嵌函数速查 |
| `:quit` / `quit` | `Ctrl+D` | 退出 `bc0` |

---

## 6. CLI 接口规格

```text
Usage: bc0 [OPTIONS] [FILES]...

Arguments:
  [FILES]...                 依次执行的 bc 脚本文件

Options:
  -e, --eval <EXPR>          直接执行一段表达式并输出结果（可多次指定）
  -s, --scale <N>            初始小数位数 [default: 5]
      --standard             使用标准 bc 默认精度 (等价于 --scale 0)
  -l, --mathlib              兼容 POSIX -l 参数（若未显式指定 --scale，则设为 20）
      --posix                严格 POSIX 模式（禁用 GNU 长标识符与非标准扩展语句）
      --no-tui               即使在 TTY 中也禁用 TUI，使用纯行交互模式
      --history-file <PATH>  指定历史记录文件路径
      --no-history           不读写磁盘历史文件
  -h, --help                 打印帮助信息
  -V, --version              打印版本信息
```

> **兼容细节**：当用户传入传统命令 `bc0 -l` 时，与标准 `bc -l` 一致将 `scale` 初始化为 `20`；未传 `-l` 与 `--scale` 时，采用 `bc0` 默认的 `scale = 5`。

---

## 7. 技术选型与依赖规划

| 领域 | 推荐 Crate | 选型理由 |
| :--- | :--- | :--- |
| 任意精度整数底层 | `num-bigint`, `num-traits`, `num-integer` | 成熟稳定的 Rust 大整数实现，便于在其上精确实现保留尾随零的 `BcNum` 与 POSIX 截断语义 |
| Inline TUI 渲染 | `ratatui` | 现代 Rust TUI 事实标准，原生支持 `Viewport::Inline` 与 `insert_before`，无全屏侵入感 |
| 终端底层事件 | `crossterm` | 跨平台（macOS / Linux / Windows）Raw Mode 与按键事件处理 |
| 模糊搜索匹配 | `nucleo-matcher` | Helix 编辑器同款高性能模糊匹配引擎，用于历史搜索与补全排序 |
| 命令行解析 | `clap` (`derive`) | 规范化子参数、短选项兼容与帮助生成 |
| 历史持久化 | `serde`, `serde_json`, `directories` | 结构化 JSONL 历史记录读写与跨平台 XDG 目录定位 |
| 错误管理 | `thiserror` | 清晰的层级错误定义，便于渲染带行列位置的语法/运行时诊断 |

---

## 8. 测试与验证策略

1. **POSIX 差分测试（Differential Testing）**
   - 构建自动化测试集，将 `bc0 --standard --posix` 与系统原生 `bc`（及 `bc -l`）在大量表达式、进制转换、数组传参、递归、`auto` 动态作用域、`scale`/`length` 边界用例上的输出逐字比对。
2. **高精度科学/金融数学测试**
   - 使用高精度参考值（如 Python `decimal` / `mpmath` / `numpy-financial` 生成的黄金测试向量）校验 `scale = 5`、`scale = 20`、`scale = 50` 下的精度与收敛性。
   - 覆盖异常边界：除零、负数开方、非正数取对数、`irr` 无实数解、`ibase`/`obase` 越界等。
3. **Inline TUI 无头测试**
   - 利用 `ratatui::backend::TestBackend` 模拟按键事件流，对以下场景进行状态机与渲染快照验证：
     - 普通求值与 `insert_before` 输出流；
     - `↑`/`↓` 历史切换与草稿恢复；
     - `Tab` 补全候选排序、插入与括号自动闭合；
     - `Ctrl+R` 历史按表达式/结果模糊检索及结果回填；
     - `Alt+V` 内存变量列表（标量、数组、自定义函数）实时同步。
4. **管道与非 TTY 集成测试**
   - 通过子进程 stdin/stdout 重定向测试，确保管道输出零 ANSI 转义符，退出码语义准确。

---

## 9. 分阶段实施路线图

| 阶段 | 目标与交付物 | 关键验收标准 |
| :--- | :--- | :--- |
| **Phase 1: 数值与基础解析内核** | 实现 `BcNum`、`ibase`/`obase`、Lexer、Pratt Parser、基础表达式求值与批处理模式 | `echo "1/3" \| bc0` 输出 `.33333`；四则、取模、整幂、`sqrt` 通过单元测试 |
| **Phase 2: 完整 POSIX 语法与运行时** | 实现控制流、自定义函数、`auto` 动态作用域、稀疏数组、`last` 与 GNU 常用扩展 | POSIX 差分测试套件 100% 通过 |
| **Phase 3: 内嵌科学 & 金融函数库** | 实现 `-l` 数学库、扩展科学/统计函数与金融函数库，并建立统一函数元数据注册表 | 各函数在 `scale = 5/20/50` 下精度达标，边界错误提示清晰 |
| **Phase 4: Inline TUI 基础与历史导航** | 搭建 `ratatui` Inline Viewport、多行编辑器、语法高亮、`insert_before` 输出、上下键历史与 JSONL 持久化 | 不进入全屏；支持多行编辑、原生滚动复制、`Ctrl+C` 中断耗时计算 |
| **Phase 5: 补全、历史查询与变量检视** | 实现补全弹窗、历史（含结果）模糊搜索界面、内存变量检视面板与 `:meta` 命令 | `Tab` 补全、`Ctrl+R` 查历史（含结果）、`Alt+V` 看全部内存变量流畅可用 |
