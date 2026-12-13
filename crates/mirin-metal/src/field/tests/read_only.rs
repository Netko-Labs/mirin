use super::{ctrl, key, press, press_in, shift, Board, Edit, Field, KeyEnv};

#[test]
fn read_only_allows_selection_and_copy_without_cut_paste_or_typing() {
    let mut field = Field::new("日本語");
    field.read_only = true;
    let mut board = Board(Some("untouched".into()));
    assert_eq!(press(&mut field, &ctrl("a"), false), Edit::Moved);
    for stroke in [
        key("j", Some("字")),
        key("space", Some(" ")),
        key("backspace", None),
        ctrl("delete"),
        ctrl("v"),
        ctrl("x"),
    ] {
        assert_eq!(
            press_in(&mut field, &stroke, false, &mut board, None),
            Edit::Handled
        );
        assert_eq!(field.buffer, "日本語");
        assert_eq!(field.selection(), 0..3);
        assert_eq!(board.0.as_deref(), Some("untouched"));
    }
    press(&mut field, &key("right", None), false);
    press(&mut field, &shift("left"), false);
    press_in(&mut field, &ctrl("c"), false, &mut board, None);
    assert_eq!(board.0.as_deref(), Some("語"));
    assert_eq!(
        press(&mut field, &key("enter", None), false),
        Edit::Submitted
    );
}

#[test]
fn read_only_keeps_focus_navigation_even_in_a_tab_typing_editor() {
    let mut field = Field::new("draft");
    field.read_only = true;
    let mut board = Board::default();
    let mut env = KeyEnv {
        multiline: true,
        insert_tab: true,
        shift_tab_to_driver: true,
        submit_on_enter: false,
        secure: true,
        clipboard: &mut board,
        lines: None,
    };
    field.select_all();
    assert_eq!(field.key(&ctrl("c"), &mut env), Edit::None);
    assert_eq!(field.key(&key("tab", None), &mut env), Edit::FocusNext);
    assert_eq!(field.key(&shift("tab"), &mut env), Edit::FocusPrevious);
    assert_eq!(field.key(&key("enter", None), &mut env), Edit::Handled);
    assert_eq!(field.key(&ctrl("enter"), &mut env), Edit::Submitted);
    assert_eq!(field.buffer, "draft");
    assert_eq!(board.0, None);
}
