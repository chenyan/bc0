use crate::runtime::env::MemorySnapshot;
use crate::stdlib::BUILTINS;
use crate::tui::fuzzy::fuzzy_score;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompletionKind {
    Var,
    Array,
    UserFn,
    Builtin(&'static str),
    Keyword,
    Register,
    MetaCmd,
}

impl CompletionKind {
    pub fn badge(&self) -> &'static str {
        match self {
            CompletionKind::Var => "var",
            CompletionKind::Array => "arr",
            CompletionKind::UserFn => "user",
            CompletionKind::Builtin(cat) => cat,
            CompletionKind::Keyword => "kw",
            CompletionKind::Register => "reg",
            CompletionKind::MetaCmd => "cmd",
        }
    }

    fn priority(&self) -> i32 {
        match self {
            CompletionKind::MetaCmd => 40,
            CompletionKind::Var | CompletionKind::Array => 30,
            CompletionKind::UserFn => 28,
            CompletionKind::Builtin(_) => 20,
            CompletionKind::Register => 15,
            CompletionKind::Keyword => 10,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionItem {
    pub label: String,
    pub insert_text: String,
    pub kind: CompletionKind,
    pub detail: String,
    pub summary: String,
    /// Move cursor left by this many chars after inserting (e.g. inside `()`).
    pub cursor_back: usize,
}

#[derive(Debug, Clone)]
pub struct CompletionResult {
    pub start_char: usize,
    pub end_char: usize,
    pub items: Vec<CompletionItem>,
}

const META_COMMANDS: &[(&str, &str)] = &[
    (":vars", "查看当次启动后内存中全部变量的类型和值 (Alt+V)"),
    (":history", "打开运行历史（含结果）查询界面 (Ctrl+R)"),
    (":funcs", "浏览内嵌科学/金融函数与用户自定义函数 (Alt+F)"),
    (":scale", "快捷设置默认小数位数，如 :scale 10"),
    (":reset", "重置本次会话全部变量与函数"),
    (":help", "显示快捷键与功能速查 (F1)"),
    (":quit", "退出 bc0 (Ctrl+D)"),
];

const REGISTERS: &[(&str, &str)] = &[
    ("scale", "小数位数寄存器 (默认 5) / 也可用作 scale(x)"),
    ("ibase", "输入进制 (2..=16，默认 10)"),
    ("obase", "输出进制 (>=2，默认 10)"),
    ("last", "上一次表达式计算结果"),
];

const CORE_BUILTINS: &[(&str, &str, &str)] = &[
    ("sqrt", "sqrt(x)", "POSIX 平方根"),
    ("length", "length(x)", "POSIX 有效十进制数字位数"),
];

const KEYWORDS: &[(&str, &str)] = &[
    ("define", "定义自定义函数"),
    ("auto", "声明函数动态作用域局部变量"),
    ("if", "条件分支语句"),
    ("else", "条件否则分支"),
    ("while", "while 循环"),
    ("for", "for 循环"),
    ("return", "函数返回值"),
    ("break", "跳出当前循环"),
    ("continue", "继续下一次循环"),
    ("print", "格式化输出表达式或字符串"),
    ("quit", "退出计算器"),
    ("void", "无返回值函数修饰符"),
];

/// Extract the active token prefix around `cursor_char` and generate ranked completion candidates.
pub fn compute_completions(
    text: &str,
    cursor_char: usize,
    memory: &MemorySnapshot,
) -> CompletionResult {
    let chars: Vec<char> = text.chars().collect();
    let end_char = cursor_char.min(chars.len());

    // Find start of current line to check if we are completing a `:meta` command
    let mut line_start = end_char;
    while line_start > 0 && chars[line_start - 1] != '\n' {
        line_start -= 1;
    }
    let before_cursor_on_line: String = chars[line_start..end_char].iter().collect();
    let trimmed_line = before_cursor_on_line.trim_start();

    if trimmed_line.starts_with(':') && !trimmed_line.contains(' ') {
        let leading_ws = before_cursor_on_line.chars().count() - trimmed_line.chars().count();
        let start_char = line_start + leading_ws;
        let prefix = trimmed_line;

        let mut scored = Vec::new();
        for &(cmd, summary) in META_COMMANDS {
            if let Some(s) = fuzzy_score(prefix, cmd) {
                scored.push((
                    s + CompletionKind::MetaCmd.priority(),
                    CompletionItem {
                        label: cmd.to_string(),
                        insert_text: cmd.to_string(),
                        kind: CompletionKind::MetaCmd,
                        detail: cmd.to_string(),
                        summary: summary.to_string(),
                        cursor_back: 0,
                    },
                ));
            }
        }
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.label.cmp(&b.1.label)));
        return CompletionResult {
            start_char,
            end_char,
            items: scored.into_iter().map(|(_, item)| item).collect(),
        };
    }

    // Normal identifier prefix scan
    let mut start_char = end_char;
    while start_char > 0 {
        let c = chars[start_char - 1];
        if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' {
            start_char -= 1;
        } else {
            break;
        }
    }
    let prefix: String = chars[start_char..end_char].iter().collect();

    let mut scored: Vec<(i32, CompletionItem)> = Vec::new();

    // 1. Session scalar variables
    for sc in &memory.scalars {
        if let Some(s) = fuzzy_score(&prefix, &sc.name) {
            scored.push((
                s + CompletionKind::Var.priority(),
                CompletionItem {
                    label: sc.name.clone(),
                    insert_text: sc.name.clone(),
                    kind: CompletionKind::Var,
                    detail: format!("= {}", sc.value.format_pretty()),
                    summary: format!("Scalar (scale={})", sc.value.scale()),
                    cursor_back: 0,
                },
            ));
        }
    }

    // 2. Session arrays
    for arr in &memory.arrays {
        if let Some(s) = fuzzy_score(&prefix, &arr.name) {
            scored.push((
                s + CompletionKind::Array.priority(),
                CompletionItem {
                    label: format!("{}[]", arr.name),
                    insert_text: format!("{}[]", arr.name),
                    kind: CompletionKind::Array,
                    detail: format!("Array[len={}]", arr.elements.len()),
                    summary: "内存数组".to_string(),
                    cursor_back: 1,
                },
            ));
        }
    }

    // 3. User-defined functions
    for uf in &memory.user_functions {
        if let Some(s) = fuzzy_score(&prefix, &uf.name) {
            let (ins, back) = if uf.param_count == 0 {
                (format!("{}()", uf.name), 0)
            } else {
                (format!("{}()", uf.name), 1)
            };
            scored.push((
                s + CompletionKind::UserFn.priority(),
                CompletionItem {
                    label: format!("{}()", uf.name),
                    insert_text: ins,
                    kind: CompletionKind::UserFn,
                    detail: uf.signature.clone(),
                    summary: "用户自定义函数".to_string(),
                    cursor_back: back,
                },
            ));
        }
    }

    // 4. Core POSIX builtins (`sqrt`, `length`)
    for &(name, sig, summary) in CORE_BUILTINS {
        if let Some(s) = fuzzy_score(&prefix, name) {
            scored.push((
                s + CompletionKind::Builtin("posix").priority(),
                CompletionItem {
                    label: name.to_string(),
                    insert_text: format!("{name}()"),
                    kind: CompletionKind::Builtin("posix"),
                    detail: sig.to_string(),
                    summary: summary.to_string(),
                    cursor_back: 1,
                },
            ));
        }
    }

    // 5. Stdlib embedded functions (POSIX -l, Scientific, Stats, Financial)
    for b in BUILTINS {
        if let Some(s) = fuzzy_score(&prefix, b.name) {
            let (ins, back) = if b.max_args == 0 {
                (format!("{}()", b.name), 0)
            } else {
                (format!("{}()", b.name), 1)
            };
            scored.push((
                s + CompletionKind::Builtin(b.category.tag()).priority(),
                CompletionItem {
                    label: b.name.to_string(),
                    insert_text: ins,
                    kind: CompletionKind::Builtin(b.category.tag()),
                    detail: b.signature.to_string(),
                    summary: b.summary.to_string(),
                    cursor_back: back,
                },
            ));
        }
    }

    // 6. Special registers
    for &(reg, summary) in REGISTERS {
        if let Some(s) = fuzzy_score(&prefix, reg) {
            scored.push((
                s + CompletionKind::Register.priority(),
                CompletionItem {
                    label: reg.to_string(),
                    insert_text: reg.to_string(),
                    kind: CompletionKind::Register,
                    detail: "内置寄存器".to_string(),
                    summary: summary.to_string(),
                    cursor_back: 0,
                },
            ));
        }
    }

    // 7. Keywords
    for &(kw, summary) in KEYWORDS {
        if let Some(s) = fuzzy_score(&prefix, kw) {
            scored.push((
                s + CompletionKind::Keyword.priority(),
                CompletionItem {
                    label: kw.to_string(),
                    insert_text: kw.to_string(),
                    kind: CompletionKind::Keyword,
                    detail: "关键字".to_string(),
                    summary: summary.to_string(),
                    cursor_back: 0,
                },
            ));
        }
    }

    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.label.cmp(&b.1.label)));

    CompletionResult {
        start_char,
        end_char,
        items: scored.into_iter().map(|(_, item)| item).collect(),
    }
}
