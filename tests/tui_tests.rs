use bc0::history::HistoryManager;
use bc0::runtime::Engine;
use bc0::tui::app::{App, AppAction, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;
use ratatui::backend::TestBackend;

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn ctrl(ch: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(ch), KeyModifiers::CONTROL)
}

fn type_str(app: &mut App, s: &str) {
    for c in s.chars() {
        app.handle_key(key(KeyCode::Char(c)));
    }
}

fn render_to_string(app: &App, width: u16, height: u16) -> String {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal.draw(|f| app.render(f)).unwrap();
    let buf = terminal.backend().buffer();
    let mut out = String::new();
    for y in 0..height {
        for x in 0..width {
            out.push_str(buf[(x, y)].symbol());
        }
        out.push('\n');
    }
    out
}

#[test]
fn test_tui_eval_history_arrows_and_draft_preservation() {
    let mut app = App::new(Engine::new(5, false), HistoryManager::in_memory());

    // Submit first calculation
    type_str(&mut app, "1/3");
    let screen = render_to_string(&app, 80, app.desired_height(24));
    assert!(screen.contains(">> 1/3"), "screen:\n{screen}");
    let AppAction::Commit(block) = app.handle_key(key(KeyCode::Enter)) else {
        panic!("expected Commit");
    };
    let committed_expr: String = block.lines[0].spans.iter().map(|s| s.content.as_ref()).collect();
    let committed_res: String = block.lines[1].spans.iter().map(|s| s.content.as_ref()).collect();
    assert_eq!(committed_expr, ">> 1/3");
    assert_eq!(committed_res, ".33333");
    assert_eq!(app.history.entries().len(), 1);
    assert_eq!(app.history.entries()[0].result.as_deref(), Some(".33333"));

    // Submit second calculation
    type_str(&mut app, "price = 125.50");
    assert!(matches!(app.handle_key(key(KeyCode::Enter)), AppAction::Commit(_)));

    // Type a draft, press Up twice, then Down twice -> draft restored!
    type_str(&mut app, "draft_expr");
    app.handle_key(key(KeyCode::Up));
    assert_eq!(app.editor.text(), "price = 125.50");
    app.handle_key(key(KeyCode::Up));
    assert_eq!(app.editor.text(), "1/3");
    app.handle_key(key(KeyCode::Down));
    assert_eq!(app.editor.text(), "price = 125.50");
    app.handle_key(key(KeyCode::Down));
    assert_eq!(app.editor.text(), "draft_expr");
}

#[test]
fn test_tui_completion_vars_and_functions() {
    let mut app = App::new(Engine::new(5, false), HistoryManager::in_memory());
    type_str(&mut app, "principal = 500000");
    app.handle_key(key(KeyCode::Enter));

    // Complete user variable `princ` -> unique match `principal` applied immediately
    type_str(&mut app, "princ");
    app.handle_key(key(KeyCode::Tab));
    assert_eq!(app.editor.text(), "principal");
    assert_eq!(app.mode, Mode::Normal);

    // `prin` matches both `principal` (var) and `print` (kw), with user var ranked #1
    app.editor.clear();
    type_str(&mut app, "prin");
    app.handle_key(key(KeyCode::Tab));
    assert!(matches!(app.mode, Mode::Completion { .. }));
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.editor.text(), "principal");

    // Complete built-in financial function `pm` -> opens completion popup with `pmt`, `ppmt`, etc.
    app.editor.clear();
    type_str(&mut app, "pm");
    app.handle_key(key(KeyCode::Tab));
    assert!(matches!(app.mode, Mode::Completion { .. }));

    let screen = render_to_string(&app, 90, app.desired_height(24));
    assert!(screen.contains("Completion"), "screen:\n{screen}");
    assert!(screen.contains("pmt"), "screen:\n{screen}");

    // Confirm top match (`pmt`) -> inserts `pmt()` with cursor inside parentheses
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.editor.text(), "pmt()");
    assert_eq!(app.editor.cursor_char_idx(), 4);
}

#[test]
fn test_tui_history_explorer_search_and_result_insert() {
    let mut app = App::new(Engine::new(5, false), HistoryManager::in_memory());
    type_str(&mut app, "100 / 8");
    app.handle_key(key(KeyCode::Enter));
    type_str(&mut app, "2 ^ 10");
    app.handle_key(key(KeyCode::Enter));

    // Open History Explorer with Ctrl+R and search by result `12.5`
    app.handle_key(ctrl('r'));
    assert!(matches!(app.mode, Mode::History { .. }));
    type_str(&mut app, "12.5");

    let screen = render_to_string(&app, 90, 14);
    assert!(screen.contains("History Search"), "screen:\n{screen}");
    assert!(screen.contains("100 / 8"), "screen:\n{screen}");
    assert!(screen.contains("12.50000"), "screen:\n{screen}");

    // Ctrl+Y inserts the historical result directly into the editor
    app.handle_key(ctrl('y'));
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(app.editor.text(), "12.50000");
}

#[test]
fn test_tui_memory_variables_inspector() {
    let mut app = App::new(Engine::new(5, false), HistoryManager::in_memory());
    type_str(&mut app, "rate_m = 0.003; cf[0] = -100; cf[1] = 150");
    app.handle_key(key(KeyCode::Enter));
    type_str(&mut app, "define double(x) { return x * 2 }");
    app.handle_key(key(KeyCode::Enter));

    // Open Variables Inspector via Ctrl+V
    app.handle_key(ctrl('v'));
    assert!(matches!(app.mode, Mode::Vars { .. }));

    let screen = render_to_string(&app, 90, 14);
    assert!(screen.contains("Memory Variables"), "screen:\n{screen}");
    assert!(screen.contains("rate_m"), "screen:\n{screen}");
    assert!(screen.contains("Scalar"), "screen:\n{screen}");
    assert!(screen.contains("cf[]"), "screen:\n{screen}");
    assert!(screen.contains("Array"), "screen:\n{screen}");
    assert!(screen.contains("double()"), "screen:\n{screen}");
    assert!(screen.contains("UserFn"), "screen:\n{screen}");
}

#[test]
fn test_tui_multiline_auto_continuation() {
    let mut app = App::new(Engine::new(5, false), HistoryManager::in_memory());
    type_str(&mut app, "define sq(x) {");
    assert!(matches!(app.handle_key(key(KeyCode::Enter)), AppAction::Continue));
    assert!(app.editor.text().contains('\n'));
    type_str(&mut app, "return x * x");
    assert!(matches!(app.handle_key(key(KeyCode::Enter)), AppAction::Continue));
    type_str(&mut app, "}");
    assert!(matches!(app.handle_key(key(KeyCode::Enter)), AppAction::Commit(_)));

    // Verify defined function works
    type_str(&mut app, "sq(9)");
    assert!(matches!(app.handle_key(key(KeyCode::Enter)), AppAction::Commit(_)));
    assert_eq!(app.history.entries().last().unwrap().result.as_deref(), Some("81"));
}
