use std::cmp::Ordering;
use std::sync::LazyLock;

use regex::Regex;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

static PUNCTUATION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^\w\s]").unwrap());

pub fn comparison_key(text: &str) -> String {
    PUNCTUATION
        .replace_all(&spelling_key(text), "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Sorts "Part 2" before "Part 10".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Numbered<T>(pub T);

impl<T: AsRef<str> + Eq> Ord for Numbered<T> {
    fn cmp(&self, other: &Self) -> Ordering {
        let (one, two) = (self.0.as_ref(), other.0.as_ref());
        let (mut left, mut right) = (one, two);
        while let (Some(a), Some(b)) = (left.chars().next(), right.chars().next()) {
            let order = if a.is_ascii_digit() && b.is_ascii_digit() {
                let (a, b) = (take_number(&mut left), take_number(&mut right));
                a.len().cmp(&b.len()).then_with(|| a.cmp(b))
            } else {
                left = &left[a.len_utf8()..];
                right = &right[b.len_utf8()..];
                a.cmp(&b)
            };
            if order.is_ne() {
                return order;
            }
        }
        left.len().cmp(&right.len()).then_with(|| one.cmp(two))
    }
}

impl<T: AsRef<str> + Eq> PartialOrd for Numbered<T> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// The digits at the start, without leading zeros.
fn take_number<'a>(text: &mut &'a str) -> &'a str {
    let end = text.find(|c: char| !c.is_ascii_digit());
    let (number, rest) = text.split_at(end.unwrap_or(text.len()));
    *text = rest;
    number.trim_start_matches('0')
}

/// Also takes "FatBub" and "Fat Bub" for the same name.
pub fn name_key(text: &str) -> String {
    comparison_key(text).replace(' ', "")
}

pub fn spelling_key(text: &str) -> String {
    let unaccented: String = text.nfkd().filter(|&c| !is_combining_mark(c)).collect();
    unaccented.to_lowercase()
}

/// Without characters nobody can see and without needless spaces. Joiners stay between letters, where Persian and emoji
/// need them.
pub fn tidy(text: &str) -> String {
    let visible: String = text
        .chars()
        .filter(|c| !matches!(c, '\u{200b}' | '\u{2060}' | '\u{feff}'))
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let words: Vec<&str> = visible.split_whitespace().collect();
    words
        .join(" ")
        .trim_matches(['\u{200c}', '\u{200d}', ' '])
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tidying_removes_only_what_nobody_sees() {
        assert_eq!(
            tidy("\u{200d}\u{200b}sleepy\u{200b} \u{200b}\u{a0}randy "),
            "sleepy randy"
        );
        assert_eq!(tidy("می\u{200c}خواهم"), "می\u{200c}خواهم");
    }

    #[test]
    fn numbers_in_names_count_as_numbers() {
        let sorted = [
            "",
            "1",
            "2",
            "10",
            "10 a",
            "part",
            "part 02",
            "part 2",
            "part 2 b",
            "part 10",
            "past",
            "گوگوش",
        ];
        let mut names = sorted;
        names.reverse();
        names.sort_by_key(|name| Numbered(*name));
        assert_eq!(names, sorted);
    }

    #[test]
    fn comparison_ignores_accents_case_punctuation_and_spacing() {
        assert_eq!(comparison_key("  Beyoncé:  HALO! "), "beyonce halo");
        assert_eq!(comparison_key("گوگوش"), "گوگوش");
    }
}
