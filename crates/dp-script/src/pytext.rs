//! Python `str` behaviour the reference compiler relies on.

/// `str.isspace()`: Rust's `is_whitespace` plus the four ASCII separators
/// Python also treats as whitespace.
pub fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// `str.split()` with no arguments.
pub fn split_ws(s: &str) -> Vec<&str> {
    s.split(is_space).filter(|w| !w.is_empty()).collect()
}

/// `s.split()[0]`, which raises IndexError on a whitespace-only string.
pub fn first_word_ws(s: &str) -> Option<&str> {
    split_ws(s).into_iter().next()
}

/// `s.split(" ")[0]`.
pub fn first_word_space(s: &str) -> &str {
    s.split(' ').next().unwrap_or("")
}

/// `str.strip()` with no arguments.
pub fn strip(s: &str) -> &str {
    s.trim_matches(is_space)
}

pub fn lstrip_st(s: &str) -> &str {
    s.trim_start_matches([' ', '\t'])
}

pub fn rstrip_st(s: &str) -> &str {
    s.trim_end_matches([' ', '\t'])
}

/// Python `int(str)` for base 10: surrounding whitespace, optional sign,
/// digits with single underscores between them.
pub fn py_int(s: &str) -> Option<i64> {
    let t = strip(s);
    let (neg, digits) = match t.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    if digits.is_empty()
        || digits.starts_with('_')
        || digits.ends_with('_')
        || digits.contains("__")
    {
        return None;
    }
    let mut v: i64 = 0;
    for c in digits.chars() {
        if c == '_' {
            continue;
        }
        let d = c.to_digit(10)?;
        v = v.checked_mul(10)?.checked_add(i64::from(d))?;
    }
    Some(if neg { -v } else { v })
}

/// Python `re` `\w` for str patterns (approximation: Unicode alphanumerics and `_`).
pub fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// `re.subn(r'\b' + re.escape(key) + r'\b', value, line)`: returns the new
/// line and the number of replacements.
pub fn replace_word(line: &str, key: &str, value: &str) -> (String, usize) {
    if key.is_empty() {
        return (line.to_string(), 0);
    }
    let boundary = |pos: usize| -> bool {
        let before = line.get(..pos).and_then(|s| s.chars().next_back());
        let after = line.get(pos..).and_then(|s| s.chars().next());
        before.is_some_and(is_word) != after.is_some_and(is_word)
    };
    let mut out = String::with_capacity(line.len());
    let mut count = 0;
    let mut copied = 0;
    let mut search = 0;
    while let Some(rel) = line.get(search..).and_then(|s| s.find(key)) {
        let start = search + rel;
        let end = start + key.len();
        if boundary(start) && boundary(end) {
            out.push_str(line.get(copied..start).unwrap_or(""));
            out.push_str(value);
            copied = end;
            search = end;
            count += 1;
        } else {
            // Advance by one character.
            let step = line
                .get(start..)
                .and_then(|s| s.chars().next())
                .map_or(1, char::len_utf8);
            search = start + step;
        }
        if search > line.len() {
            break;
        }
    }
    out.push_str(line.get(copied..).unwrap_or(""));
    (out, count)
}

/// Python `repr(str)`: used only for error messages and tests.
pub fn py_repr(s: &str) -> String {
    let quote = if s.contains('\'') && !s.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::new();
    out.push(quote);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                out.push_str(&format!("\\x{:02x}", c as u32))
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_boundaries_follow_key_edges() {
        assert_eq!(
            replace_word("STRING PATH", "PATH", "C:\\x"),
            ("STRING C:\\x".into(), 1)
        );
        assert_eq!(
            replace_word("MYPATH PATH_X PATH", "PATH", "y").0,
            "MYPATH PATH_X y"
        );
        // Trailing space in the key: \b after the space needs a word char next.
        assert_eq!(
            replace_word("FUNCTION foo()", "FUNCTION ", "FUN ").0,
            "FUN foo()"
        );
        assert_eq!(replace_word("FUNCTION  foo()", "FUNCTION ", "FUN ").1, 0);
        assert_eq!(
            replace_word("DEFAULTDELAY 100", "DEFAULTDELAY", "_DEFAULTDELAY=").0,
            "_DEFAULTDELAY= 100"
        );
        assert_eq!(replace_word("aa", "a", "b").1, 0);
    }

    #[test]
    fn ints() {
        assert_eq!(py_int(" 12 "), Some(12));
        assert_eq!(py_int("-3"), Some(-3));
        assert_eq!(py_int("1_000"), Some(1000));
        assert_eq!(py_int("1__0"), None);
        assert_eq!(py_int("0x10"), None);
        assert_eq!(py_int(""), None);
    }

    #[test]
    fn splits() {
        assert_eq!(split_ws(" a\tb  c "), ["a", "b", "c"]);
        assert_eq!(first_word_ws("\r"), None);
        assert_eq!(first_word_space(" a"), "");
    }
}
