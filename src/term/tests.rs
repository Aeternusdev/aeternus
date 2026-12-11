use super::*;
use crate::parser::Parser;
fn feed(t: &mut Term, s: &str) {
    let mut p = Parser::new();
    p.advance(t, s.as_bytes());
}
fn spans(t: &Term, q: &str) -> Vec<(usize, usize, usize, usize)> {
    t.search(q, usize::MAX).iter().map(|m| (m.start.line, m.start.col, m.end.line, m.end.col)).collect()
}
#[test]
fn search_finds_matches_in_scrollback_and_screen() {
    let mut t = Term::new(20, 3);
    feed(&mut t, "foo one\r\nbar\r\nfoo two\r\nbaz\r\nfoo three");
    assert_eq!(spans(&t, "foo"), vec![(0, 0, 0, 2), (2, 0, 2, 2), (4, 0, 4, 2)]);
    assert!(spans(&t, "nothing").is_empty());
    assert!(spans(&t, "").is_empty());
}
#[test]
fn search_smart_case() {
    let mut t = Term::new(20, 3);
    feed(&mut t, "Hello hello HELLO");
    assert_eq!(spans(&t, "hello").len(), 3);
    assert_eq!(spans(&t, "Hello"), vec![(0, 0, 0, 4)]);
    assert_eq!(spans(&t, "HELLO"), vec![(0, 12, 0, 16)]);
}
#[test]
fn search_spans_wrapped_rows_but_not_line_breaks() {
    let mut t = Term::new(5, 4);
    feed(&mut t, "abcdefgh\r\nxy\r\nzw");
    assert_eq!(spans(&t, "def"), vec![(0, 3, 1, 0)]);
    assert!(spans(&t, "yz").is_empty());
}
#[test]
fn search_skips_wide_spacers() {
    let mut t = Term::new(10, 2);
    feed(&mut t, "你好吗");
    assert_eq!(spans(&t, "好吗"), vec![(0, 2, 0, 4)]);
}
#[test]
fn search_keeps_most_recent_when_limited() {
    let mut t = Term::new(10, 3);
    feed(&mut t, "a\r\na\r\na\r\na\r\na");
    let m = t.search("a", 2);
    assert_eq!(m.len(), 2);
    assert_eq!((m[0].start.line, m[1].start.line), (3, 4));
}
#[test]
fn search_alt_screen_only_searches_screen() {
    let mut t = Term::new(10, 2);
    feed(&mut t, "x1\r\nx2\r\nx3\r\n\x1b[?1049h\x1b[Hx4");
    let m = t.search("x", usize::MAX);
    assert_eq!(m.len(), 1);
    assert_eq!(m[0].start.line, t.abs_line(0));
}
#[test]
fn scroll_to_line_brings_match_into_view() {
    let mut t = Term::new(10, 3);
    for i in 0..20 {
        feed(&mut t, &format!("line{i}\r\n"));
    }
    let m = t.search("line2", usize::MAX)[0];
    assert!(t.scroll_to_line(m.start.line));
    assert!(t.abs_line(0) <= m.start.line && m.start.line <= t.abs_line(t.rows() - 1));
    assert!(!t.scroll_to_line(m.start.line));
}
#[test]
fn scroll_region() {
    let mut t = Term::new(10, 5);
    feed(&mut t, "\x1b[2;4r");
    feed(&mut t, "a\r\nb\r\nc\r\n");
    let dump = t.dump();
    assert!(dump.contains('a'));
    assert!(dump.contains('b'));
    assert!(dump.contains('c'));
}
#[test]
fn scroll_region_limits_scrollback() {
    let mut t = Term::new(10, 5);
    feed(&mut t, "top\r\n");
    feed(&mut t, "\x1b[2;4r");
    for i in 0..10 {
        feed(&mut t, &format!("{i}\r\n"));
    }
    assert!(!t.scroll_display(1));
}
#[test]
fn erase_display_modes() {
    let mut t = Term::new(5, 3);
    feed(&mut t, "aaaaa\r\nbbbbb\r\nccccc");
    feed(&mut t, "\x1b[2;3H");
    feed(&mut t, "\x1b[0J");
    let dump = t.dump();
    assert!(dump.contains("aaaaa"));
    assert!(!dump.contains("bbbbb"));
    assert!(!dump.contains("ccccc"));
    let mut t2 = Term::new(5, 3);
    feed(&mut t2, "aaaaa\r\nbbbbb\r\nccccc");
    feed(&mut t2, "\x1b[2;3H");
    feed(&mut t2, "\x1b[1J");
    let dump2 = t2.dump();
    assert!(!dump2.contains("aaaaa"));
    assert!(dump2.contains("ccccc"));
    let mut t3 = Term::new(5, 3);
    feed(&mut t3, "aaaaa\r\nbbbbb\r\nccccc");
    feed(&mut t3, "\x1b[2J");
    let dump3 = t3.dump();
    assert!(!dump3.contains('a'));
    assert!(!dump3.contains('b'));
    assert!(!dump3.contains('c'));
}
#[test]
fn erase_line_modes() {
    let mut t = Term::new(5, 1);
    feed(&mut t, "abcde");
    feed(&mut t, "\x1b[3G");
    feed(&mut t, "\x1b[0K");
    assert_eq!(t.grid.row(0).iter().map(|c| c.ch).collect::<String>(), "ab   ");
    let mut t2 = Term::new(5, 1);
    feed(&mut t2, "abcde");
    feed(&mut t2, "\x1b[3G");
    feed(&mut t2, "\x1b[1K");
    assert_eq!(t2.grid.row(0).iter().map(|c| c.ch).collect::<String>(), "   de");
}
#[test]
fn wrap_sets_wrapline_and_moves_cursor() {
    let mut t = Term::new(5, 2);
    feed(&mut t, "abcdef");
    assert_eq!(t.grid.row(0)[4].flags & WRAPLINE, WRAPLINE);
    assert_eq!(t.cursor.row, 1);
    assert_eq!(t.cursor.col, 1);
    assert_eq!(t.grid.row(1)[0].ch, 'f');
}
#[test]
fn sgr_basic_colors() {
    let mut t = Term::new(5, 1);
    feed(&mut t, "\x1b[31;44mx");
    let cell = t.grid.row(0)[0];
    assert_eq!(cell.fg, Color::Indexed(1));
    assert_eq!(cell.bg, Color::Indexed(4));
}
#[test]
fn sgr_extended_38_48_semicolon() {
    let mut t = Term::new(5, 1);
    feed(&mut t, "\x1b[38;2;10;20;30;48;5;9mx");
    let cell = t.grid.row(0)[0];
    assert_eq!(cell.fg, Color::Rgb(10, 20, 30));
    assert_eq!(cell.bg, Color::Indexed(9));
}
#[test]
fn sgr_extended_colon_truecolor_no_colorspace() {
    let mut t = Term::new(5, 1);
    feed(&mut t, "\x1b[38:2:10:20:30mx");
    let cell = t.grid.row(0)[0];
    assert_eq!(cell.fg, Color::Rgb(10, 20, 30));
}
#[test]
fn sgr_extended_colon_truecolor_with_colorspace() {
    let mut t = Term::new(5, 1);
    feed(&mut t, "\x1b[38:2::10:20:30mx");
    let cell = t.grid.row(0)[0];
    assert_eq!(cell.fg, Color::Rgb(10, 20, 30));
}
#[test]
fn sgr_colon_does_not_break_alignment() {
    let mut t = Term::new(5, 1);
    feed(&mut t, "\x1b[38:2::10:20:30;1mx");
    let cell = t.grid.row(0)[0];
    assert_eq!(cell.fg, Color::Rgb(10, 20, 30));
    assert_eq!(cell.flags & flags::BOLD, flags::BOLD);
}
#[test]
fn sgr_58_59_do_not_break_params() {
    let mut t = Term::new(5, 1);
    feed(&mut t, "\x1b[58:2::1:2:3;59;1mx");
    let cell = t.grid.row(0)[0];
    assert_eq!(cell.fg, Color::Default);
    assert_eq!(cell.bg, Color::Default);
    assert_eq!(cell.flags & flags::BOLD, flags::BOLD);
    assert_eq!(t.underline_color(&cell), None);
}
#[test]
fn sgr_58_sets_underline_color() {
    let mut t = Term::new(10, 1);
    feed(&mut t, "\x1b[4;58:2::1:2:3ma\x1b[58;5;9mb\x1b[59mc\x1b[58:5:4md\x1b[0me");
    let row = t.grid.row(0);
    assert_eq!(t.underline_color(&row[0]), Some(Color::Rgb(1, 2, 3)));
    assert_eq!(t.underline_color(&row[1]), Some(Color::Indexed(9)));
    assert_eq!(t.underline_color(&row[2]), None);
    assert_eq!(t.underline_color(&row[3]), Some(Color::Indexed(4)));
    assert_eq!(t.underline_color(&row[4]), None);
}
#[test]
fn underline_color_survives_links_and_combining_marks() {
    let mut t = Term::new(10, 1);
    feed(&mut t, "\x1b[58;2;7;8;9m\x1b]8;;https://a.b\x1b\\e\u{0301}\x1b]8;;\x1b\\x");
    let row = t.grid.row(0);
    assert_eq!(t.underline_color(&row[0]), Some(Color::Rgb(7, 8, 9)));
    assert_eq!(t.link(&row[0]), Some("https://a.b"));
    assert_eq!(t.cluster(&row[0]), Some("\u{0301}"));
    assert_eq!(t.underline_color(&row[1]), Some(Color::Rgb(7, 8, 9)));
    assert_eq!(t.link(&row[1]), None);
}
#[test]
fn sgr_underline_styles() {
    let mut t = Term::new(10, 1);
    feed(&mut t, "\x1b[4ma\x1b[4:2mb\x1b[4:3mc\x1b[4:4md\x1b[4:5me\x1b[21mf\x1b[24mg\x1b[4:3;4mh");
    let style = |c: usize| {
        let f = t.grid.row(0)[c].flags;
        (f & flags::UNDERLINE != 0, f & flags::UNDERLINE_STYLE)
    };
    assert_eq!(style(0), (true, 0));
    assert_eq!(style(1), (true, flags::UNDERLINE_DOUBLE));
    assert_eq!(style(2), (true, flags::UNDERLINE_CURLY));
    assert_eq!(style(3), (true, flags::UNDERLINE_DOTTED));
    assert_eq!(style(4), (true, flags::UNDERLINE_DASHED));
    assert_eq!(style(5), (true, flags::UNDERLINE_DOUBLE));
    assert_eq!(style(6), (false, 0));
    assert_eq!(style(7), (true, 0));
}
#[test]
fn sgr_blink_flag() {
    let mut t = Term::new(10, 1);
    feed(&mut t, "\x1b[5ma\x1b[25mb\x1b[6mc\x1b[0md");
    let blink = |c: usize| t.grid.row(0)[c].flags & flags::BLINK != 0;
    assert!(blink(0) && !blink(1) && blink(2) && !blink(3));
}
#[test]
fn selection_basic_text() {
    let mut t = Term::new(10, 2);
    feed(&mut t, "hello\r\nworld");
    t.selection_start(0, 0, SelMode::Simple);
    t.selection_update(0, 4);
    assert_eq!(t.selection_text(), Some("hello".to_string()));
}
#[test]
fn wide_char_takes_two_cells() {
    let mut t = Term::new(10, 1);
    feed(&mut t, "你好");
    assert_eq!(t.grid.row(0)[0].ch, '你');
    assert_eq!(t.grid.row(0)[1].flags & WIDE_SPACER, WIDE_SPACER);
    assert_eq!(t.grid.row(0)[2].ch, '好');
    assert_eq!(t.grid.row(0)[3].flags & WIDE_SPACER, WIDE_SPACER);
    assert_eq!(t.cursor.col, 4);
}
#[test]
fn wide_char_selection_skips_continuation() {
    let mut t = Term::new(10, 1);
    feed(&mut t, "你好!");
    t.selection_start(0, 0, SelMode::Simple);
    t.selection_update(0, 4);
    assert_eq!(t.selection_text(), Some("你好!".to_string()));
}
#[test]
fn keypad_application_mode() {
    let mut t = Term::new(5, 1);
    feed(&mut t, "\x1b=");
    assert!(t.app_keypad);
    feed(&mut t, "\x1b>");
    assert!(!t.app_keypad);
}
#[test]
fn combining_char_does_not_advance_cursor() {
    let mut t = Term::new(10, 1);
    feed(&mut t, "e");
    let col_after_e = t.cursor.col;
    feed(&mut t, "\u{0301}");
    assert_eq!(t.cursor.col, col_after_e);
}
fn assert_no_half_pairs(t: &Term) {
    for r in 0..t.rows() {
        let row = t.grid.row(r);
        for c in 0..row.len() {
            if row[c].flags & WIDE_SPACER != 0 {
                assert!(c > 0 && is_wide(row[c - 1].ch), "orphan spacer at {r},{c}: {}", t.dump());
            }
            if is_wide(row[c].ch) {
                assert!(
                    c + 1 < row.len() && row[c + 1].flags & WIDE_SPACER != 0,
                    "unpaired wide half at {r},{c}: {}",
                    t.dump()
                );
            }
        }
    }
}
fn row_text(t: &Term, r: usize) -> String {
    t.grid.row(r).iter().map(|c| c.ch).collect()
}
#[test]
fn wide_overwrite_lead_clears_spacer() {
    let mut t = Term::new(6, 1);
    feed(&mut t, "你好\x1b[1Gx");
    assert_eq!(row_text(&t, 0), "x 好   ");
    assert_eq!(t.grid.row(0)[1].flags & WIDE_SPACER, 0);
    assert_no_half_pairs(&t);
}
#[test]
fn wide_overwrite_spacer_with_ascii_clears_lead() {
    let mut t = Term::new(6, 1);
    feed(&mut t, "你好\x1b[2Gx");
    assert_eq!(row_text(&t, 0), " x好   ");
    assert_no_half_pairs(&t);
}
#[test]
fn wide_overwrite_spacer_with_print_clears_lead() {
    let mut t = Term::new(6, 1);
    feed(&mut t, "你好\x1b[2Gé");
    assert_eq!(row_text(&t, 0), " é好   ");
    assert_no_half_pairs(&t);
}
#[test]
fn wide_over_offset_wide() {
    let mut t = Term::new(6, 1);
    feed(&mut t, "你好\x1b[2G世");
    assert_eq!(t.grid.row(0)[0].ch, ' ');
    assert_eq!(t.grid.row(0)[1].ch, '世');
    assert_eq!(t.grid.row(0)[3].flags & WIDE_SPACER, 0);
    assert_no_half_pairs(&t);
}
#[test]
fn wide_erase_chars_on_spacer() {
    let mut t = Term::new(6, 1);
    feed(&mut t, "你好\x1b[2G\x1b[1X");
    assert_eq!(row_text(&t, 0), "  好   ");
    assert_no_half_pairs(&t);
    let mut t = Term::new(6, 1);
    feed(&mut t, "你好\x1b[1G\x1b[3X");
    assert_eq!(row_text(&t, 0), "      ");
    assert_no_half_pairs(&t);
}
#[test]
fn wide_insert_chars_on_spacer() {
    let mut t = Term::new(6, 1);
    feed(&mut t, "你ab\x1b[2G\x1b[1@");
    assert_eq!(row_text(&t, 0), "   ab ");
    assert_no_half_pairs(&t);
}
#[test]
fn wide_insert_chars_pushes_pair_off_edge() {
    let mut t = Term::new(6, 1);
    feed(&mut t, "abc你\x1b[1G\x1b[2@");
    assert_eq!(row_text(&t, 0), "  abc ");
    assert_no_half_pairs(&t);
}
#[test]
fn wide_delete_chars() {
    let mut t = Term::new(6, 1);
    feed(&mut t, "你好\x1b[2G\x1b[1P");
    assert_eq!(row_text(&t, 0), " 好    ");
    assert_no_half_pairs(&t);
    let mut t = Term::new(6, 1);
    feed(&mut t, "你好\x1b[1G\x1b[3P");
    assert_eq!(row_text(&t, 0), "      ");
    assert_no_half_pairs(&t);
}
#[test]
fn wide_resize_cuts_pair() {
    let mut t = Term::new(6, 1);
    feed(&mut t, "ab你");
    t.resize(3, 2);
    assert_eq!(row_text(&t, 0), "ab ");
    assert_eq!(row_text(&t, 1), "   ");
    assert_no_half_pairs(&t);
    let mut t = Term::new(6, 2);
    feed(&mut t, "\x1b[?1049hab你");
    t.resize(3, 2);
    assert_eq!(row_text(&t, 0), "ab ");
    assert_no_half_pairs(&t);
}

#[test]
fn reflow_wraps_long_line_on_narrower_cols() {
    let mut t = Term::new(10, 1);
    feed(&mut t, "abcdefghij");
    t.resize(5, 2);
    assert_eq!(row_text(&t, 0), "abcde");
    assert_eq!(row_text(&t, 1), "fghij");
    assert_eq!(t.grid.row(0)[4].flags & WRAPLINE, WRAPLINE);
}

#[test]
fn reflow_rejoins_wrapped_rows_on_wider_cols() {
    let mut t = Term::new(5, 2);
    feed(&mut t, "abcdefghij");
    t.resize(10, 1);
    assert_eq!(row_text(&t, 0), "abcdefghij");
}

#[test]
fn reflow_preserves_cursor_mid_line() {
    let mut t = Term::new(10, 1);
    feed(&mut t, "abcdefghij\x1b[1;3H");
    t.resize(5, 2);
    assert_eq!(t.cursor.row, 0);
    assert_eq!(t.cursor.col, 2);
    assert_eq!(row_text(&t, 0), "abcde");
}

#[test]
fn reflow_rejoins_line_split_across_scrollback_and_grid() {
    let mut t = Term::new(5, 1);
    feed(&mut t, "abcde");
    feed(&mut t, "f\r\n");
    feed(&mut t, "g");
    t.resize(10, 2);
    assert_eq!(row_text(&t, 0), "abcdef    ");
    assert_eq!(row_text(&t, 1), "g         ");
}

#[test]
fn reflow_keeps_short_output_on_screen() {
    let mut t = Term::new(40, 20);
    feed(&mut t, "red green blue\r\n");
    t.resize(30, 12);
    assert_eq!(row_text(&t, 0).trim_end(), "red green blue");
    assert_eq!(t.cursor.row, 1);
    assert!(!t.scroll_display(1));
    t.resize(50, 25);
    assert_eq!(row_text(&t, 0).trim_end(), "red green blue");
    assert_eq!(t.cursor.row, 1);
}

#[test]
fn reflow_keeps_full_screen_anchored_to_bottom() {
    let mut t = Term::new(10, 4);
    feed(&mut t, "1\r\n2\r\n3\r\n4\r\n5");
    t.resize(8, 3);
    assert_eq!(row_text(&t, 2).trim_end(), "5");
    assert_eq!(t.cursor.row, 2);
    t.resize(10, 5);
    assert_eq!(row_text(&t, 0).trim_end(), "1");
    assert_eq!(row_text(&t, 4).trim_end(), "5");
}

#[test]
fn dec_special_graphics() {
    let mut t = Term::new(10, 1);
    feed(&mut t, "\x1b(0lqk\x1b(Bx");
    assert_eq!(row_text(&t, 0), "┌─┐x      ");
    let mut t = Term::new(10, 1);
    feed(&mut t, "\x1b)0a\x0eq\x0fq");
    assert_eq!(row_text(&t, 0), "a─q       ");
}
#[test]
fn decsc_restores_charset() {
    let mut t = Term::new(10, 1);
    feed(&mut t, "\x1b(0\x1b7\x1b(B\x1b8q");
    assert_eq!(t.grid.row(0)[0].ch, '─');
}
#[test]
fn rep_repeats_last_char() {
    let mut t = Term::new(10, 1);
    feed(&mut t, "ab\x1b[3b");
    assert_eq!(row_text(&t, 0), "abbbb     ");
}
#[test]
fn tab_stops() {
    let mut t = Term::new(20, 1);
    feed(&mut t, "\tx");
    assert_eq!(t.grid.row(0)[8].ch, 'x');
    let mut t = Term::new(20, 1);
    feed(&mut t, "\x1b[3g\x1b[4G\x1bH\r\tx");
    assert_eq!(t.grid.row(0)[3].ch, 'x');
    let mut t = Term::new(30, 1);
    feed(&mut t, "\x1b[2Ix");
    assert_eq!(t.grid.row(0)[16].ch, 'x');
    assert_eq!(t.cursor.col, 17);
    let mut t = Term::new(30, 1);
    feed(&mut t, "\x1b[20G\x1b[Zy");
    assert_eq!(t.grid.row(0)[16].ch, 'y');
}
#[test]
fn insert_mode_shifts_text() {
    let mut t = Term::new(6, 1);
    feed(&mut t, "abc\r\x1b[4hX\x1b[4lY");
    assert_eq!(row_text(&t, 0), "XYbc  ");
    let mut t = Term::new(6, 1);
    feed(&mut t, "abc\r\x1b[4hXY");
    assert_eq!(row_text(&t, 0), "XYabc ");
}
#[test]
fn origin_mode_addresses_region() {
    let mut t = Term::new(10, 6);
    feed(&mut t, "\x1b[3;5r\x1b[?6h\x1b[1;1Hx");
    assert_eq!(t.grid.row(2)[0].ch, 'x');
    feed(&mut t, "\x1b[10;1H");
    assert_eq!(t.cursor.row, 4);
    feed(&mut t, "\x1b[6n");
    assert_eq!(String::from_utf8_lossy(&t.replies), "\x1b[3;1R");
    feed(&mut t, "\x1b[?6l");
    assert_eq!(t.cursor.row, 0);
}
#[test]
fn cursor_up_stops_at_margin() {
    let mut t = Term::new(10, 6);
    feed(&mut t, "\x1b[2;5r\x1b[4;1H\x1b[10A");
    assert_eq!(t.cursor.row, 1);
}
#[test]
fn newline_mode() {
    let mut t = Term::new(10, 3);
    feed(&mut t, "\x1b[20habc\ndef");
    assert_eq!(row_text(&t, 1), "def       ");
}
#[test]
fn decaln_fills_screen() {
    let mut t = Term::new(3, 2);
    feed(&mut t, "\x1b#8");
    assert_eq!(row_text(&t, 0), "EEE");
    assert_eq!(row_text(&t, 1), "EEE");
}
fn shell_session(t: &mut Term) {
    feed(t, "\x1b]133;A\x07$ \x1b]133;B\x07ls\r\n\x1b]133;C\x07a\r\nb\r\n\r\n\x1b]133;D;0\x07");
    feed(t, "\x1b]133;A\x07$ \x1b]133;B\x07true\r\n\x1b]133;C\x07\x1b]133;D;0\x07");
    feed(t, "\x1b]133;A\x07$ \x1b]133;B\x07echo hi\r\n\x1b]133;C\x07hi\r\n\x1b]133;D;0\x07");
    feed(t, "\x1b]133;A\x07$ ");
}
#[test]
fn osc133_marks_prompts() {
    let mut t = Term::new(20, 4);
    shell_session(&mut t);
    assert_eq!(t.prompt_lines(), vec![0, 4, 5, 7]);
    assert_eq!(t.command_outputs(), vec![(1, 2), (6, 6)]);
    t.resize(5, 3);
    t.resize(20, 4);
    assert_eq!(t.prompt_lines().len(), 4);
    assert_eq!(t.select_command_output().as_deref(), Some("hi"));
}
#[test]
fn osc133_marks_survive_prompt_redraw_but_not_clear() {
    let mut t = Term::new(10, 4);
    feed(&mut t, "out\r\n\x1b]133;A\x07\x1b[7m%\x1b[m         \r\x1b[K$ ls\r\x1b[J$ ls");
    assert_eq!(t.prompt_lines(), vec![1]);
    feed(&mut t, "\x1b[H\x1b[2J");
    assert!(t.prompt_lines().is_empty());
}
#[test]
fn osc133_jumps_between_prompts() {
    let mut t = Term::new(20, 4);
    shell_session(&mut t);
    assert_eq!(t.abs_line(0), 4);
    assert!(t.jump_to_prompt(true));
    assert_eq!(t.abs_line(0), 0);
    assert!(!t.jump_to_prompt(true));
    t.scroll_display(-1);
    assert!(t.jump_to_prompt(true));
    assert_eq!(t.abs_line(0), 0);
    assert!(t.jump_to_prompt(false));
    assert_eq!(t.abs_line(0), 4);
    assert!(!t.jump_to_prompt(false));
}
#[test]
fn osc133_selects_command_output() {
    let mut t = Term::new(20, 4);
    shell_session(&mut t);
    assert_eq!(t.select_command_output().as_deref(), Some("hi"));
    assert_eq!(t.select_command_output().as_deref(), Some("a\nb"));
    assert_eq!(t.abs_line(0), 1);
    assert_eq!(t.select_command_output(), None);
}
#[test]
fn osc133_without_output_marks_uses_prompt_end() {
    let mut t = Term::new(20, 6);
    feed(&mut t, "\x1b]133;A\x07$ \x1b]133;B\x07ls\r\nx\r\ny\r\n\x1b]133;A\x07$ ");
    assert_eq!(t.command_outputs(), vec![(1, 2)]);
    let mut t = Term::new(20, 6);
    feed(&mut t, "\x1b]133;A\x07$ ls\r\nx\r\n\x1b]133;A\x07$ ");
    assert_eq!(t.command_outputs(), vec![(1, 1)]);
}
#[test]
fn osc133_accepts_fish_parameters() {
    let mut t = Term::new(30, 8);
    feed(&mut t, "\x1b]133;A;click_events=1\x07> ls\r\n\x1b]133;C;cmdline_url=ls%20-la\x07a\r\nb\r\n\x1b]133;D;0\x07");
    feed(
        &mut t,
        "\x1b]133;A;click_events=1\x07> true\r\n\x1b]133;C;cmdline_url=true\x07\x1b]133;D;0\x07",
    );
    feed(
        &mut t,
        "\x1b]133;A;click_events=1\x07> false\r\n\x1b]133;C;cmdline_url=false\x07x\r\n\x1b]133;D;1\x07",
    );
    feed(&mut t, "\x1b]133;A;click_events=1\x07> ");
    assert_eq!(t.prompt_lines(), vec![0, 3, 4, 6]);
    assert_eq!(t.command_outputs(), vec![(1, 2), (5, 5)]);
    assert_eq!(t.select_command_output().as_deref(), Some("x"));
    assert_eq!(t.select_command_output().as_deref(), Some("a\nb"));
}
#[test]
fn osc133_without_b_or_c_falls_back_to_line_after_prompt() {
    let mut t = Term::new(30, 8);
    feed(
        &mut t,
        "\x1b]133;A;click_events=1\x07> ls\r\nout\r\n\x1b]133;D;0\x07\x1b]133;A;click_events=1\x07> ",
    );
    assert_eq!(t.command_outputs(), vec![(1, 1)]);
}
#[test]
fn osc133_ignored_on_alt_screen() {
    let mut t = Term::new(20, 4);
    shell_session(&mut t);
    feed(&mut t, "\x1b[?1049h");
    assert!(!t.jump_to_prompt(true));
    assert!(t.command_outputs().is_empty());
}
#[test]
fn osc_notifications() {
    let mut t = Term::new(20, 4);
    feed(&mut t, "\x1b]9;build done\x07\x1b]9;4;1;50\x07\x1b]777;notify;Title;body; with semicolon\x07");
    assert_eq!(t.notifications.len(), 2);
    assert_eq!(t.notifications[0].title, "build done");
    assert_eq!(t.notifications[1].title, "Title");
    assert_eq!(t.notifications[1].body, "body; with semicolon");
    assert!(!t.notifications[1].only_unfocused);
}
#[test]
fn osc99_notifications() {
    let mut t = Term::new(20, 4);
    feed(
        &mut t,
        "\x1b]99;i=1:d=0;Hel\x1b\\\x1b]99;i=1:d=0;lo\x1b\\\x1b]99;i=1:p=body:u=2:o=unfocused;world\x1b\\",
    );
    feed(&mut t, "\x1b]99;e=1;aGk=\x1b\\\x1b]99;p=?;\x1b\\\x1b]99;;\x1b\\");
    assert_eq!(t.notifications.len(), 2);
    let n = &t.notifications[0];
    assert_eq!((n.title.as_str(), n.body.as_str()), ("Hello", "world"));
    assert_eq!(n.urgency, Urgency::Critical);
    assert!(n.only_unfocused);
    assert_eq!(t.notifications[1].title, "hi");
}
#[test]
fn notifications_are_bounded() {
    let mut t = Term::new(20, 4);
    for _ in 0..100 {
        feed(&mut t, "\x1b]9;x\x07");
    }
    assert_eq!(t.notifications.len(), NOTIFY_QUEUE_MAX);
    t.notifications.clear();
    feed(&mut t, &format!("\x1b]777;notify;{};b\x07", "t".repeat(1000)));
    assert_eq!(t.notifications[0].title.chars().count(), NOTIFY_TITLE_MAX);
}
#[test]
fn osc22_pointer_shape() {
    let mut t = Term::new(20, 4);
    feed(&mut t, "\x1b]22;pointer\x07");
    assert_eq!(t.pointer_shape(), Some(CursorIcon::Pointer));
    feed(&mut t, "\x1b]22;bogus\x07");
    assert_eq!(t.pointer_shape(), Some(CursorIcon::Pointer));
    feed(&mut t, "\x1b]22;>bogus,watch\x07");
    assert_eq!(t.pointer_shape(), Some(CursorIcon::Wait));
    feed(&mut t, "\x1b]22;=crosshair\x07");
    assert_eq!(t.pointer_shape(), Some(CursorIcon::Crosshair));
    feed(&mut t, "\x1b]22;<\x07");
    assert_eq!(t.pointer_shape(), Some(CursorIcon::Pointer));
    feed(&mut t, "\x1b]22;<\x07\x1b]22;<\x07");
    assert_eq!(t.pointer_shape(), None);
    feed(&mut t, "\x1b]22;text\x07\x1b]22;\x07");
    assert_eq!(t.pointer_shape(), None);
    feed(&mut t, "\x1b]22;grab\x07\x1bc");
    assert_eq!(t.pointer_shape(), None);
}
fn xtgettcap(t: &mut Term, names: &[&str]) -> Vec<String> {
    let hex: Vec<String> = names.iter().map(|n| hex_encode(n.as_bytes())).collect();
    t.replies.clear();
    feed(t, &format!("\x1bP+q{}\x1b\\", hex.join(";")));
    let r = String::from_utf8(std::mem::take(&mut t.replies)).unwrap();
    r.split_inclusive("\x1b\\").map(str::to_string).collect()
}
fn tcap_value(reply: &str) -> Option<Vec<u8>> {
    let body = reply.strip_prefix("\x1bP1+r")?.strip_suffix("\x1b\\")?;
    hex_decode(body.split_once('=')?.1.as_bytes())
}
#[test]
fn xtgettcap_known_capabilities() {
    let mut t = Term::new(20, 4);
    let r = xtgettcap(&mut t, &["TN", "Co", "colors", "Smulx", "Setulc", "Sync"]);
    assert_eq!(r.len(), 6);
    assert_eq!(r[0], format!("\x1bP1+r{}={}\x1b\\", hex_encode(b"TN"), hex_encode(b"xterm-aeternus")));
    assert_eq!(tcap_value(&r[1]).unwrap(), b"256");
    assert_eq!(tcap_value(&r[2]).unwrap(), b"256");
    assert_eq!(tcap_value(&r[3]).unwrap(), b"\x1b[4:%p1%dm");
    assert!(tcap_value(&r[4]).unwrap().starts_with(b"\x1b[58:2::"));
    assert_eq!(tcap_value(&r[5]).unwrap(), b"\x1b[?2026%?%p1%{1}%-%tl%eh%;");
}
#[test]
fn xtgettcap_booleans_and_unknown() {
    let mut t = Term::new(20, 4);
    let r = xtgettcap(&mut t, &["RGB", "nope", "Tc"]);
    assert_eq!(
        r,
        vec![
            format!("\x1bP1+r{}\x1b\\", hex_encode(b"RGB")),
            "\x1bP0+r\x1b\\".to_string(),
            format!("\x1bP1+r{}\x1b\\", hex_encode(b"Tc")),
        ]
    );
    t.replies.clear();
    feed(&mut t, "\x1bP+qZZ;5\x1b\\");
    assert_eq!(t.replies, b"\x1bP0+r\x1b\\\x1bP0+r\x1b\\");
}
#[test]
fn xtgettcap_lowercase_hex() {
    let mut t = Term::new(20, 4);
    let mut p = crate::parser::Parser::new();
    p.advance(&mut t, b"\x1bP+q544e\x1b\\");
    assert_eq!(tcap_value(&String::from_utf8(t.replies.clone()).unwrap()).unwrap(), b"xterm-aeternus");
}
fn decrqss(t: &mut Term, pt: &str) -> String {
    t.replies.clear();
    feed(t, &format!("\x1bP$q{pt}\x1b\\"));
    String::from_utf8(std::mem::take(&mut t.replies)).unwrap()
}
#[test]
fn decrqss_sgr() {
    let mut t = Term::new(20, 4);
    assert_eq!(decrqss(&mut t, "m"), "\x1bP1$r0m\x1b\\");
    feed(&mut t, "\x1b[0m\x1b[48;2;1;2;3m");
    assert_eq!(decrqss(&mut t, "m"), "\x1bP1$r0;48:2::1:2:3m\x1b\\");
    feed(&mut t, "\x1b[0;1;3;4:3;5;7;9;31;102;58;5;200m");
    assert_eq!(decrqss(&mut t, "m"), "\x1bP1$r0;1;3;4:3;5;7;9;31;102;58:5:200m\x1b\\");
    feed(&mut t, "\x1b[0;2;8;21;38;5;123;48;5;4;58:2::10:20:30m");
    assert_eq!(decrqss(&mut t, "m"), "\x1bP1$r0;2;4:2;8;38:5:123;44;58:2::10:20:30m\x1b\\");
}
#[test]
fn decrqss_sgr_round_trips() {
    let mut t = Term::new(20, 4);
    feed(&mut t, "\x1b[1;4:5;38;2;9;8;7;48;5;99;58;2;1;1;1m");
    let reply = decrqss(&mut t, "m");
    let sgr = reply.strip_prefix("\x1bP1$r").unwrap().strip_suffix("\x1b\\").unwrap().to_string();
    let mut u = Term::new(20, 4);
    feed(&mut u, &format!("\x1b[{sgr}"));
    assert_eq!(decrqss(&mut u, "m"), reply);
}
#[test]
fn decrqss_scroll_region_and_cursor_style() {
    let mut t = Term::new(20, 10);
    assert_eq!(decrqss(&mut t, "r"), "\x1bP1$r1;10r\x1b\\");
    feed(&mut t, "\x1b[3;7r");
    assert_eq!(decrqss(&mut t, "r"), "\x1bP1$r3;7r\x1b\\");
    feed(&mut t, "\x1b[6 q");
    assert_eq!(decrqss(&mut t, " q"), "\x1bP1$r6 q\x1b\\");
    feed(&mut t, "\x1b[3 q");
    assert_eq!(decrqss(&mut t, " q"), "\x1bP1$r3 q\x1b\\");
    feed(&mut t, "\x1b[2 q");
    assert_eq!(decrqss(&mut t, " q"), "\x1bP1$r2 q\x1b\\");
}
#[test]
fn decrqss_unknown() {
    let mut t = Term::new(20, 4);
    for pt in ["\"p", "s", "t", "", "mm"] {
        assert_eq!(decrqss(&mut t, pt), "\x1bP0$r\x1b\\", "{pt:?}");
    }
}
#[test]
fn utf8_continuation_byte_9c_does_not_end_strings() {
    let mut t = Term::new(10, 1);
    feed(&mut t, "\x1b]2;aⓜb\x07ok");
    assert_eq!(t.title, "aⓜb");
    assert_eq!(row_text(&t, 0), "ok        ");
    feed(&mut t, "\x1b]2;cⓜd\x1b\\");
    assert_eq!(t.title, "cⓜd");
}
#[test]
fn unknown_dcs_is_ignored() {
    let mut t = Term::new(10, 1);
    feed(&mut t, "\x1bP1;2|whatever\x1b\\\x1bPq#0;2;0;0;0~\x1b\\ok");
    assert!(t.replies.is_empty());
    assert_eq!(row_text(&t, 0), "ok        ");
}
#[test]
fn osc22_query_current() {
    let mut t = Term::new(20, 4);
    feed(&mut t, "\x1b]22;?__current__\x1b\\");
    assert_eq!(t.replies, b"\x1b]22;0\x1b\\");
    t.replies.clear();
    feed(&mut t, "\x1b]22;>wait\x07\x1b]22;?__current__\x1b\\");
    assert_eq!(t.replies, b"\x1b]22;wait\x1b\\");
}
#[test]
fn osc22_query_support() {
    let mut t = Term::new(20, 4);
    feed(&mut t, "\x1b]22;?pointer,crosshair,no-such-name,wait\x1b\\");
    assert_eq!(t.replies, b"\x1b]22;1,1,0,1\x1b\\");
}
#[test]
fn bell_sets_flag() {
    let mut t = Term::new(3, 1);
    feed(&mut t, "\x07");
    assert!(t.bell);
    let mut t = Term::new(3, 1);
    feed(&mut t, "\x1b]0;title\x07");
    assert!(!t.bell);
    assert_eq!(t.title, "title");
}
#[test]
fn combining_marks_join_previous_cell() {
    let mut t = Term::new(10, 1);
    feed(&mut t, "e\u{0301}x");
    assert_eq!(t.grid.row(0)[0].ch, 'e');
    assert_eq!(t.cluster(&t.grid.row(0)[0]), Some("\u{0301}"));
    assert_eq!(t.grid.row(0)[1].ch, 'x');
    t.selection_start(0, 0, SelMode::Simple);
    t.selection_update(0, 1);
    assert_eq!(t.selection_text().unwrap(), "e\u{0301}x");
}
#[test]
fn combining_at_wrap_edge() {
    let mut t = Term::new(3, 2);
    feed(&mut t, "abc\u{0301}");
    assert_eq!(t.cluster(&t.grid.row(0)[2]), Some("\u{0301}"));
    assert_eq!(t.cursor.row, 0);
}
#[test]
fn zwj_sequence_is_one_cell_pair() {
    let mut t = Term::new(10, 1);
    feed(&mut t, "👨\u{200D}👩\u{200D}👧!");
    assert_eq!(t.grid.row(0)[0].ch, '👨');
    assert_eq!(t.cluster(&t.grid.row(0)[0]), Some("\u{200D}👩\u{200D}👧"));
    assert_eq!(t.grid.row(0)[2].ch, '!');
}
#[test]
fn emoji_modifier_joins() {
    let mut t = Term::new(10, 1);
    feed(&mut t, "👍🏽x");
    assert_eq!(t.cluster(&t.grid.row(0)[0]), Some("🏽"));
    assert_eq!(t.grid.row(0)[2].ch, 'x');
}
#[test]
fn osc7_sets_cwd() {
    let mut t = Term::new(10, 1);
    feed(&mut t, "\x1b]7;file://host/home/me/my%20dir\x07");
    assert_eq!(t.cwd.as_deref(), Some("/home/me/my dir"));
}
#[test]
fn osc8_hyperlinks() {
    let mut t = Term::new(20, 1);
    feed(&mut t, "\x1b]8;;https://example.com\x1b\\link\x1b]8;;\x1b\\ no");
    assert_eq!(t.link_at(0, 0).as_deref(), Some("https://example.com"));
    assert_eq!(t.link_at(0, 3).as_deref(), Some("https://example.com"));
    assert_eq!(t.link_at(0, 5), None);
    feed(&mut t, "\x1b[0m");
    assert_eq!(t.link_at(0, 0).as_deref(), Some("https://example.com"));
}
#[test]
fn url_detection() {
    let mut t = Term::new(60, 2);
    feed(&mut t, "see (https://example.com/a_b?x=1). ok mailto:me@x.org");
    assert_eq!(t.url_at(0, 10).as_deref(), Some("https://example.com/a_b?x=1"));
    assert_eq!(t.url_at(0, 2), None);
    assert_eq!(t.url_at(0, 45).as_deref(), Some("mailto:me@x.org"));
    let mut t = Term::new(10, 3);
    feed(&mut t, "http://abcdefghijklmn");
    assert_eq!(t.url_at(1, 3).as_deref(), Some("http://abcdefghijklmn"));
}
#[test]
fn each_screen_keeps_its_own_saved_cursor() {
    let mut t = Term::new(80, 24);
    feed(&mut t, "\x1b[3;2Hshell\x1b[?1049h\x1b[7;6H\x1b7\x1b[1;1Hx\x1b[?1049l");
    assert_eq!((t.cursor.row, t.cursor.col), (2, 6));
    feed(&mut t, "\x1b[1;1H\x1b8");
    assert_eq!((t.cursor.row, t.cursor.col), (2, 6));
    feed(&mut t, "\x1b[?1049h\x1b8");
    assert_eq!((t.cursor.row, t.cursor.col), (6, 5));
    feed(&mut t, "\x1b[?1049l\x1b[?47h\x1b[2;2H\x1b7\x1b[?47l\x1b8");
    assert_eq!((t.cursor.row, t.cursor.col), (2, 6));
}

#[test]
fn kitty_keyboard_protocol() {
    let mut t = Term::new(10, 1);
    feed(&mut t, "\x1b[?u");
    assert_eq!(String::from_utf8_lossy(&std::mem::take(&mut t.replies)), "\x1b[?0u");
    feed(&mut t, "\x1b[>31u\x1b[?u");
    assert_eq!(String::from_utf8_lossy(&std::mem::take(&mut t.replies)), "\x1b[?1u");
    feed(&mut t, "\x1b[?1049h");
    assert_eq!(t.kb_flags, 0);
    feed(&mut t, "\x1b[?1049l");
    assert_eq!(t.kb_flags, 1);
    feed(&mut t, "\x1b[<u");
    assert_eq!(t.kb_flags, 0);
    feed(&mut t, "\x1b[=1;1u");
    assert_eq!(t.kb_flags, 1);
    feed(&mut t, "\x1b[=1;3u");
    assert_eq!(t.kb_flags, 0);
}
#[test]
fn pixel_size_reports() {
    let mut t = Term::new(10, 5);
    t.cell_px = (8, 16);
    feed(&mut t, "\x1b[14t\x1b[16t\x1b[18t");
    assert_eq!(String::from_utf8_lossy(&t.replies), "\x1b[4;80;80t\x1b[6;16;8t\x1b[8;5;10t");
}
#[test]
fn osc4_query_uses_configured_palette() {
    let mut cfg = crate::config::Config::defaults();
    cfg.palette.ansi[200] = [1, 2, 3];
    let mut t = Term::new(10, 1);
    t.apply_config(&cfg);
    feed(&mut t, "\x1b]4;200;?\x07");
    assert_eq!(
        String::from_utf8_lossy(&std::mem::take(&mut t.replies)),
        "\x1b]4;200;rgb:0101/0202/0303\x1b\\"
    );
    feed(&mut t, "\x1b]4;200;#0a0b0c\x07\x1bc\x1b]4;200;?\x07");
    assert_eq!(String::from_utf8_lossy(&t.replies), "\x1b]4;200;rgb:0101/0202/0303\x1b\\");
}
#[test]
fn decrqm_reports_new_modes() {
    let mut t = Term::new(10, 1);
    feed(&mut t, "\x1b[4h\x1b[4$p\x1b[?6$p");
    assert_eq!(String::from_utf8_lossy(&t.replies), "\x1b[4;1$y\x1b[?6;2$y");
}
#[test]
fn sgr_reset_keeps_link_and_underline_styles() {
    let mut t = Term::new(10, 1);
    feed(&mut t, "\x1b[4:3ma\x1b[4:0mb");
    assert_ne!(t.grid.row(0)[0].flags & flags::UNDERLINE, 0);
    assert_eq!(t.grid.row(0)[1].flags & flags::UNDERLINE, 0);
}
#[test]
fn reflow_round_trip() {
    let mut t = Term::new(10, 4);
    feed(&mut t, "0123456789abcdef\r\nxy");
    t.resize(5, 6);
    t.resize(10, 4);
    assert_eq!(row_text(&t, 0), "0123456789");
    assert_eq!(row_text(&t, 1), "abcdef    ");
    assert_eq!(row_text(&t, 2), "xy        ");
}
#[test]
fn utf8_split_across_reads() {
    let mut t = Term::new(10, 1);
    let mut p = Parser::new();
    let bytes = "é你".as_bytes();
    for b in bytes {
        p.advance(&mut t, std::slice::from_ref(b));
    }
    assert_eq!(t.grid.row(0)[0].ch, 'é');
    assert_eq!(t.grid.row(0)[1].ch, '你');
}
#[test]
fn long_osc_is_bounded() {
    let mut t = Term::new(10, 1);
    let title = "x".repeat(100_000);
    feed(&mut t, &format!("\x1b]2;{title}\x07ok"));
    assert!(t.title.len() <= 4096);
    assert_eq!(row_text(&t, 0), "ok        ");
}
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}
#[test]
fn random_input_never_panics() {
    let pieces: [&[u8]; 24] = [
        b"\x1b[",
        b"\x1b]",
        b"\x1b(0",
        b"\x1b)0",
        b"\x0e",
        b"\x0f",
        b"\x1b#8",
        b"\x1b[?1049h",
        b"\x1b[?6h",
        b"\x1b[4h",
        b";",
        b":",
        b"9999",
        b"\x07",
        b"\x1b\\",
        "你".as_bytes(),
        "\u{0301}".as_bytes(),
        "\u{200D}".as_bytes(),
        "👍".as_bytes(),
        b"\r\n",
        b"\t",
        b"b",
        b"\x1b[3g",
        b"\x1b[>1u",
    ];
    let mut rng = Rng(0x9e3779b97f4a7c15);
    for round in 0..300 {
        let cols = 1 + (rng.next() % 40) as usize;
        let rows = 1 + (rng.next() % 12) as usize;
        let mut t = Term::new(cols, rows);
        let mut p = Parser::new();
        for _ in 0..400 {
            let r = rng.next();
            if r.is_multiple_of(3) {
                let b = (r >> 8) as u8;
                p.advance(&mut t, &[b]);
            } else {
                p.advance(&mut t, pieces[(r >> 8) as usize % pieces.len()]);
            }
            if r.is_multiple_of(97) {
                t.resize(1 + (rng.next() % 40) as usize, 1 + (rng.next() % 12) as usize);
            }
            if r.is_multiple_of(89) {
                let rr = (rng.next() % t.rows() as u64) as usize;
                let cc = (rng.next() % t.cols() as u64) as usize;
                let _ = t.url_at(rr, cc);
                t.selection_start(0, 0, SelMode::Word);
                t.selection_update(rr, cc);
                let _ = t.selection_text();
            }
            t.replies.clear();
        }
        assert!(t.cursor.row < t.rows() && t.cursor.col < t.cols(), "round {round}");
    }
}
