use super::*;

#[test]
fn the_form_opens_on_the_field_it_was_given_wherever_that_row_is() {
    assert_eq!(opens_at(&[0, 1, 2, 3], 2), 2);
    assert_eq!(opens_at(&[0, 1, 4, 5], 4), 2);
    assert_eq!(opens_at(&[0, 1, 4, 5], 5), 3);
    assert_eq!(opens_at(&[0, 1, 4, 5], 2), 0);
    assert_eq!(opens_at(&[0], 4), 0);
}

#[test]
fn a_pair_is_flagged_only_once_both_halves_have_been_left() {
    let fields = [
        Field::secret("password", "hunter2"),
        Field::secret("confirm", "hunter3"),
    ];
    let pair = |fields: &[Field]| match fields[0].value() == fields[1].value() {
        true => Vec::new(),
        false => vec![0, 1],
    };
    assert_eq!(alerted(&fields, &[], pair), [false, false]);
    assert_eq!(alerted(&fields, &[0], pair), [false, false]);
    assert_eq!(alerted(&fields, &[0, 1], pair), [true, true]);
    let same = [
        Field::secret("password", "x"),
        Field::secret("confirm", "x"),
    ];
    assert_eq!(alerted(&same, &[0, 1], pair), [false, false]);
}

#[test]
fn an_empty_text_row_shows_the_placeholder_and_passes_the_default() {
    let empty = Field::text("group name", "")
        .placeholder("enter for default (apps)")
        .default_value("apps");
    assert_eq!(empty.shown(), "enter for default (apps)");
    assert_eq!(empty.value(), "apps");
    let typed = Field::text("group name", "tools")
        .placeholder("enter for default (apps)")
        .default_value("apps");
    assert_eq!(typed.shown(), "tools");
    assert_eq!(typed.value(), "tools");
}

#[test]
fn the_table_cursor_skips_what_cannot_be_taken() {
    let selectable = [true, false, true];
    assert_eq!(table_step(&selectable, 0, true), Some(2));
    assert_eq!(table_step(&selectable, 2, false), Some(0));
    assert_eq!(table_step(&selectable, 0, false), None);
    assert_eq!(table_step(&selectable, 2, true), None);
    assert_eq!(table_step(&[true], 0, true), None);
    assert_eq!(table_step(&[true], 0, false), None);
    assert_eq!(table_step(&[], 0, true), None);
}

#[test]
fn an_empty_text_row_with_a_default_is_edited_from_empty() {
    let field = Field::text("group name", "").default_value("apps");
    assert_eq!(field.typing(), "");
    assert_eq!(field.value(), "apps");
}

#[test]
fn an_empty_text_row_shows_its_default_without_a_placeholder() {
    let field = Field::text("group name", "").default_value("apps");
    assert_eq!(field.shown(), "apps");
    let hinted = field.placeholder("enter for default (apps)");
    assert_eq!(hinted.shown(), "enter for default (apps)");
}

#[test]
fn a_text_change_row_reports_only_when_the_user_leaves_it_changed() {
    use ratatui::crossterm::event::KeyCode;
    let edited = Field::text_change("ram", "32G");
    let entered = (0, "16G".to_string());
    for key in [KeyCode::Enter, KeyCode::Esc, KeyCode::Up, KeyCode::Down] {
        assert!(leaves_changed(&edited, 0, Some(&entered), key), "{key:?}");
    }
    assert!(!leaves_changed(
        &edited,
        0,
        Some(&entered),
        KeyCode::Char('x')
    ));
    let unchanged = (0, "32G".to_string());
    assert!(!leaves_changed(
        &edited,
        0,
        Some(&unchanged),
        KeyCode::Enter
    ));
    let elsewhere = (1, "16G".to_string());
    assert!(!leaves_changed(
        &edited,
        0,
        Some(&elsewhere),
        KeyCode::Enter
    ));
    let quiet = Field::text("ram", "32G");
    assert!(!leaves_changed(&quiet, 0, Some(&entered), KeyCode::Enter));
}

#[test]
fn an_empty_optional_row_counts_as_answered() {
    assert!(!Field::text("ssh-key", "").status().0);
    assert!(Field::text("ssh-key", "").optional().status().0);
}

#[test]
fn the_cursor_stops_on_a_disabled_row_which_draws_no_tick() {
    let fields = [
        Field::text("user", ""),
        Field::secret("password", "")
            .placeholder("not set")
            .disabled(),
        Field::text("ram", "8G"),
    ];
    let visible = [0, 1, 2];
    let mut cursor = 0;
    onward(&fields, &visible, &mut cursor);
    assert_eq!(cursor, 1);
    assert_eq!(fields[1].status(), (true, "\u{00b7}"));
    assert_eq!(fields[1].shown(), "not set");
}

#[test]
fn an_inline_form_on_the_last_row_still_opens_tall_enough_for_its_fields() {
    let fields = [
        Field::text("name", "web"),
        Field::text("ram", "8G"),
        Field::action("Run", ""),
    ];
    let sizing = Sizing::of(&fields);
    assert_eq!(sizing.view(Some(1), 12), 6);
    assert_eq!(sizing.view(Some(30), 12), 12);
    assert_eq!(sizing.view(Some(30), 4), 4);
}

#[test]
fn a_pick_row_with_no_choice_shows_its_placeholder_and_keeps_an_empty_value() {
    let options = vec![Choice::new("bootc", ""), Choice::new("image-builder", "")];
    let empty = Field::pick("builder", options.clone(), None).placeholder("not set");
    let chosen = Field::pick("builder", options, Some(1)).placeholder("not set");
    assert_eq!(empty.shown(), "not set");
    assert_eq!(empty.value(), "");
    assert_eq!(chosen.shown(), "image-builder");
}

#[test]
fn a_password_pair_is_marked_only_after_its_second_row_is_left() {
    let fields = [
        Field::secret("password", "hunter2"),
        Field::secret("password again", "hunter3").again(),
    ];
    assert_eq!(unmatched_pairs(&fields, &[0], false), Vec::<usize>::new());
    assert_eq!(unmatched_pairs(&fields, &[0, 1], false), [0, 1]);
    assert!(!pairs_match(&fields));
}

#[test]
fn a_tried_submit_marks_a_pair_whose_second_row_was_never_entered() {
    let fields = [
        Field::secret("password", "hunter2"),
        Field::secret("password again", "").again(),
    ];
    assert_eq!(unmatched_pairs(&fields, &[], false), Vec::<usize>::new());
    assert_eq!(unmatched_pairs(&fields, &[], true), [0, 1]);
}

#[test]
fn a_matching_password_pair_lets_the_form_submit() {
    let fields = [
        Field::secret("password", "hunter2"),
        Field::secret("password again", "hunter2").again(),
    ];
    assert!(pairs_match(&fields));
    assert_eq!(
        unmatched_pairs(&fields, &[0, 1], false),
        Vec::<usize>::new()
    );
}

#[test]
fn a_pair_is_found_wherever_its_rows_sit() {
    let fields = [
        Field::text("user", "core"),
        Field::secret("password", "hunter2"),
        Field::secret("password again", "hunter3").again(),
    ];
    assert_eq!(unmatched_pairs(&fields, &[2], false), [1, 2]);
}

#[test]
fn a_kept_empty_secret_shows_its_placeholder() {
    crate::ui::term::freeze(crate::ui::term::Kept::Answered);
    let field = Field::secret("password", "").placeholder("not set");
    assert_eq!(field.shown(), "not set");
}
