#![allow(clippy::unwrap_used)]

mod support;

use doppio_ingest::anchor::{Span, context, locate, slice};

use support::CpuTime;

fn span(start: usize, end: usize) -> Span {
    Span { start, end }
}

#[test]
fn slicing_ascii_text_uses_one_unit_per_character() {
    assert_eq!(slice("hello world", span(6, 11)), Some("world"));
}

#[test]
fn an_astral_character_counts_as_two_units() {
    let text = "a😀b";
    assert_eq!(slice(text, span(1, 3)), Some("😀"));
    assert_eq!(slice(text, span(3, 4)), Some("b"));
}

#[test]
fn a_span_that_starts_inside_a_surrogate_pair_is_refused() {
    assert_eq!(slice("a😀b", span(2, 4)), None);
}

#[test]
fn a_span_that_ends_inside_a_surrogate_pair_is_refused() {
    assert_eq!(slice("a😀b", span(0, 2)), None);
}

#[test]
fn a_span_past_the_end_is_refused() {
    assert_eq!(slice("abc", span(1, 4)), None);
    assert_eq!(slice("abc", span(4, 5)), None);
}

#[test]
fn a_backwards_span_is_refused() {
    assert_eq!(slice("abc", span(2, 1)), None);
}

#[test]
fn an_empty_span_inside_the_text_gives_an_empty_slice() {
    assert_eq!(slice("abc", span(1, 1)), Some(""));
    assert_eq!(slice("abc", span(3, 3)), Some(""));
}

#[test]
fn bmp_characters_outside_ascii_count_as_one_unit() {
    let text = "caf\u{e9} \u{4e2d}\u{6587} end";
    assert_eq!(slice(text, span(5, 7)), Some("\u{4e2d}\u{6587}"));
}

#[test]
fn combining_marks_each_count_as_a_unit() {
    let text = "e\u{301}x";
    assert_eq!(slice(text, span(0, 2)), Some("e\u{301}"));
    assert_eq!(slice(text, span(2, 3)), Some("x"));
}

#[test]
fn a_quote_after_an_emoji_is_located_in_utf16_units() {
    let text = "😀😀 find me here";
    assert_eq!(locate(text, "find me", "", ""), Some(span(5, 12)));
}

#[test]
fn an_exact_unique_quote_is_found() {
    let text = "The quick brown fox jumps over the lazy dog.";
    let found = locate(text, "brown fox", "", "").unwrap();
    assert_eq!(slice(text, found), Some("brown fox"));
}

#[test]
fn a_missing_quote_is_not_found() {
    assert_eq!(locate("The quick brown fox", "purple cow", "", ""), None);
}

#[test]
fn an_empty_quote_is_not_found() {
    assert_eq!(locate("anything", "", "", ""), None);
    assert_eq!(locate("anything", "   ", "", ""), None);
}

#[test]
fn without_context_the_first_of_several_repeats_wins() {
    let text = "to be or not to be";
    assert_eq!(locate(text, "to be", "", ""), Some(span(0, 5)));
}

#[test]
fn a_prefix_picks_the_repeat_that_follows_it() {
    let text = "alpha: the end. beta: the end. gamma: the end.";
    let found = locate(text, "the end", "beta: ", "").unwrap();
    assert_eq!(found, span(22, 29));
}

#[test]
fn a_suffix_picks_the_repeat_that_precedes_it() {
    let text = "the end of alpha. the end of beta. the end of gamma.";
    let found = locate(text, "the end", "", " of gamma").unwrap();
    assert_eq!(slice(text, found), Some("the end"));
    assert_eq!(found.start, 35);
}

#[test]
fn prefix_and_suffix_together_beat_a_partial_match() {
    let text = "x cat sat. y cat sat. y cat ran. x cat ran.";
    let found = locate(text, "cat", "y ", " ran").unwrap();
    assert_eq!(found.start, 24);
}

#[test]
fn a_repeat_that_overlaps_another_is_still_considered() {
    let text = "aaaa";
    assert_eq!(locate(text, "aa", "aa", ""), Some(span(2, 4)));
}

#[test]
fn a_prefix_that_matches_nowhere_still_returns_a_candidate() {
    let text = "one two one two";
    assert_eq!(locate(text, "two", "zzz", "zzz"), Some(span(4, 7)));
}

#[test]
fn whitespace_runs_in_the_text_match_single_spaces_in_the_quote() {
    let text = "first line\n\n   second\tline continues";
    let found = locate(text, "first line second line", "", "").unwrap();
    assert_eq!(slice(text, found), Some("first line\n\n   second\tline"));
}

#[test]
fn the_words_around_it_beat_an_exact_match_elsewhere() {
    let text = "Take the kettle home. Then the\n  kettle broke. Take the kettle back.";
    let found = locate(text, "the kettle", "home. Then ", " broke. Take").unwrap();
    assert_eq!(slice(text, found), Some("the\n  kettle"));
    let found = locate(text, "the kettle", "broke. Take ", " back.").unwrap();
    assert_eq!(found.start, 52);
    assert_eq!(locate(text, "the kettle", "", ""), Some(span(5, 15)));
    assert_eq!(locate(text, "the kettle", "zzz", "zzz"), Some(span(5, 15)));
}

#[test]
fn an_exact_match_wins_when_the_words_around_both_fit_alike() {
    let text = "Well, it\u{2019}s so.\nit's here";
    let found = locate(text, "it's", "old ", "").unwrap();
    assert_eq!(slice(text, found), Some("it's"));
    let text = "the\nkettle one.\nthe kettle two";
    let found = locate(text, "the kettle", "gone. ", "").unwrap();
    assert_eq!(slice(text, found), Some("the kettle"));
}

#[test]
fn a_mark_that_nobody_sees_counts_as_whitespace_as_in_a_browser() {
    let text = "First\u{feff}word of it";
    let found = locate(text, "First word", "", " of it").unwrap();
    assert_eq!(slice(text, found), Some("First\u{feff}word"));
}

#[test]
fn whitespace_runs_in_the_quote_match_single_spaces_in_the_text() {
    let text = "hello big world";
    let found = locate(text, "hello \n\n big   world", "", "").unwrap();
    assert_eq!(slice(text, found), Some("hello big world"));
}

#[test]
fn a_non_breaking_space_counts_as_whitespace() {
    let text = "ten\u{a0}percent growth";
    let found = locate(text, "ten percent", "", "").unwrap();
    assert_eq!(slice(text, found), Some("ten\u{a0}percent"));
}

#[test]
fn a_quote_with_edge_whitespace_matches_without_it() {
    let text = "say hello now";
    let found = locate(text, "  hello \n", "", "").unwrap();
    assert_eq!(slice(text, found), Some("hello"));
}

#[test]
fn straight_quotes_in_the_quote_match_curly_quotes_in_the_text() {
    let text = "She said \u{201c}it\u{2019}s fine\u{201d} and left.";
    let found = locate(text, "\"it's fine\"", "", "").unwrap();
    assert_eq!(slice(text, found), Some("\u{201c}it\u{2019}s fine\u{201d}"));
}

#[test]
fn curly_quotes_in_the_quote_match_straight_quotes_in_the_text() {
    let text = "She said \"it's fine\" and left.";
    let found = locate(text, "\u{201c}it\u{2019}s fine\u{201d}", "", "").unwrap();
    assert_eq!(slice(text, found), Some("\"it's fine\""));
}

#[test]
fn a_normalized_match_reports_utf16_offsets_after_an_emoji() {
    let text = "😀 it\u{2019}s   here";
    let found = locate(text, "it's here", "", "").unwrap();
    assert_eq!(found.start, 3);
    assert_eq!(slice(text, found), Some("it\u{2019}s   here"));
}

#[test]
fn context_is_disambiguated_after_normalizing_too() {
    let text = "A: don\u{2019}t stop. B: don\u{2019}t stop. C: don\u{2019}t stop.";
    let found = locate(text, "don't stop", "B: ", "").unwrap();
    assert_eq!(found.start, 18);
}

#[test]
fn an_exact_match_wins_over_an_earlier_normalized_one() {
    let text = "it\u{2019}s here. it's here.";
    let found = locate(text, "it's here", "", "").unwrap();
    assert_eq!(found.start, 11);
}

#[test]
fn context_takes_up_to_32_units_each_side() {
    let text = format!("{}MIDDLE{}", "a".repeat(40), "b".repeat(40));
    let (prefix, suffix) = context(&text, span(40, 46));
    assert_eq!(prefix, "a".repeat(32));
    assert_eq!(suffix, "b".repeat(32));
}

#[test]
fn context_near_the_edges_is_shorter() {
    let (prefix, suffix) = context("abcdef", span(2, 4));
    assert_eq!(prefix, "ab");
    assert_eq!(suffix, "ef");
}

#[test]
fn context_never_splits_a_surrogate_pair() {
    let text = format!("{}X{}", "😀".repeat(20), "😀".repeat(20));
    let start = 40;
    let (prefix, suffix) = context(&text, span(start, start + 1));
    assert_eq!(prefix, "😀".repeat(16));
    assert_eq!(suffix, "😀".repeat(16));
}

#[test]
fn context_stops_before_a_pair_that_would_cross_the_limit() {
    let text = format!("😀{}X", "a".repeat(31));
    let (prefix, _) = context(&text, span(33, 34));
    assert_eq!(prefix, "a".repeat(31));
}

#[test]
fn context_of_an_invalid_span_is_empty() {
    assert_eq!(context("abc", span(10, 12)), (String::new(), String::new()));
    assert_eq!(context("a😀b", span(2, 3)), (String::new(), String::new()));
}

#[test]
fn a_five_megabyte_text_with_a_one_letter_quote_is_located_quickly() {
    let text = "a".repeat(5_000_000);
    let started = CpuTime::start();
    assert!(locate(&text, "a", "aaa", "").is_some());
    assert!(
        started.elapsed().as_secs() < 5,
        "took {:?}",
        started.elapsed()
    );
}

#[test]
fn a_five_megabyte_text_without_the_quote_is_searched_quickly() {
    let text = "ab ".repeat(1_700_000);
    let started = CpuTime::start();
    assert_eq!(locate(&text, "needle  in\u{2019}s", "", ""), None);
    assert!(
        started.elapsed().as_secs() < 5,
        "took {:?}",
        started.elapsed()
    );
}
