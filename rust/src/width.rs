//! 터미널 표시 폭 계산과 줄바꿈. 한글·한자·이모지는 2칸.
//! ratatui 가 화면에 그릴 때와 같은 기준(글자 묶음마다 unicode-width)으로 센다. 기준이 다르면 반전 줄·자르기가 어긋난다.
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

pub fn graphemes(s: &str) -> impl Iterator<Item = &str> {
    s.graphemes(true)
}

pub fn char_width(g: &str) -> usize {
    g.width()
}

pub fn display_width(s: &str) -> usize {
    graphemes(s).map(char_width).sum()
}

/// 공백 기준으로 줄바꿈하고, 한 단어가 폭보다 길면 글자 단위로 자른다. 원문의 줄바꿈은 유지한다.
pub fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        let mut w = 0;
        let flush = |line: &mut String, w: &mut usize, lines: &mut Vec<String>| {
            lines.push(line.trim_end().to_owned());
            line.clear();
            *w = 0;
        };
        // 공백 뒤에서 나눈다: "a b  c" → ["a ", "b ", " ", "c"]
        for token in paragraph.split_inclusive(' ') {
            let tw = display_width(token.trim_end());
            if w > 0 && w + tw > width {
                flush(&mut line, &mut w, &mut lines);
            }
            if tw > width {
                for g in graphemes(token) {
                    let cw = char_width(g);
                    if w + cw > width {
                        flush(&mut line, &mut w, &mut lines);
                    }
                    if w == 0 && g == " " {
                        continue;
                    }
                    line.push_str(g);
                    w += cw;
                }
            } else {
                let piece = if w == 0 { token.trim_start() } else { token }; // 줄 머리의 공백은 버린다
                line.push_str(piece);
                w += display_width(piece);
            }
        }
        flush(&mut line, &mut w, &mut lines);
    }
    lines
}

/// 표시 폭 기준으로 자른다 (넘치면 마지막에 …)
pub fn truncate_width(s: &str, width: usize) -> String {
    if display_width(s) <= width {
        return s.to_owned();
    }
    let mut out = String::new();
    let mut w = 0;
    for g in graphemes(s) {
        let cw = char_width(g);
        if w + cw + 1 > width {
            break;
        }
        out.push_str(g);
        w += cw;
    }
    out + "…"
}

/// 표시 폭이 width 가 되도록 오른쪽을 공백으로 채운다 (넘치면 자른다)
pub fn pad_width(s: &str, width: usize) -> String {
    let t = truncate_width(s, width);
    let pad = width.saturating_sub(display_width(&t));
    t + &" ".repeat(pad)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn width_korean_emoji_two_ascii_one() {
        assert_eq!(display_width("abc"), 3);
        assert_eq!(display_width("한글"), 4);
        assert_eq!(display_width("😇"), 2);
        assert_eq!(display_width("☔"), 2);
        assert_eq!(display_width("ハナ"), 4);
    }

    #[test]
    fn wrap_within_width_keeps_newlines_splits_long_words() {
        assert_eq!(wrap("hello world foo", 11), ["hello world", "foo"]);
        assert_eq!(wrap("a\nb", 10), ["a", "b"]);
        assert_eq!(wrap("abcdefghij", 4), ["abcd", "efgh", "ij"]);
        assert_eq!(wrap("가나다라마", 4), ["가나", "다라", "마"]);
        for line in wrap("오늘 회의만 네 개 😇 그리고 아주아주아주아주긴단어", 8) {
            assert!(display_width(&line) <= 8, "{line}");
        }
    }

    #[test]
    fn truncate_and_pad() {
        assert_eq!(truncate_width("hello", 10), "hello");
        assert_eq!(truncate_width("hello world", 6), "hello…");
        assert_eq!(truncate_width("한글한글", 5), "한글…");
        assert_eq!(pad_width("ab", 4), "ab  ");
        assert_eq!(pad_width("한글한글", 5), "한글…");
        assert_eq!(pad_width("한글한글", 6), "한글… ");
    }
}
