const REDACTED: &str = "[redacted]";
const SECRET_KEYS: [&str; 7] = [
    "access_token",
    "accesstoken",
    "refresh_token",
    "authorization",
    "bearer",
    "token",
    "code",
];

pub fn redact(text: &str) -> String {
    redact_runs(&redact_pairs(text))
}

fn redact_pairs(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    let mut i = 0;
    while i < bytes.len() {
        // `refreshToken` and `minecraft_token` are tokens too; `unicode=1` is no code.
        let whole = i == 0 || !is_word(bytes[i - 1]) || starts_with_ci(bytes, i, "token");
        match secret_value(bytes, i).filter(|_| whole) {
            Some((start, end)) => {
                out.push_str(&text[copied..start]);
                out.push_str(REDACTED);
                copied = end;
                i = end;
            }
            None => i += 1,
        }
    }
    out.push_str(&text[copied..]);
    out
}

fn secret_value(bytes: &[u8], at: usize) -> Option<(usize, usize)> {
    let key = SECRET_KEYS
        .into_iter()
        .find(|key| starts_with_ci(bytes, at, key))?;
    let after = at + key.len();
    let span = match key {
        "authorization" => {
            let start = skip_separator(bytes, after)?;
            (
                start,
                run_until(bytes, start, |b| matches!(b, b'\r' | b'\n' | b'"' | b'}')),
            )
        }
        "bearer" => {
            let start = skip_spaces(bytes, after);
            if start == after {
                return None;
            }
            (start, run_until(bytes, start, |b| !is_bearer_char(b)))
        }
        _ => {
            let start = skip_separator(bytes, after)?;
            (
                start,
                run_until(bytes, start, |b| {
                    b.is_ascii_whitespace()
                        || matches!(b, b'"' | b'\'' | b',' | b'&' | b';' | b'}' | b')' | b']')
                }),
            )
        }
    };
    (span.0 < span.1 && !bytes[span.0..].starts_with(REDACTED.as_bytes())).then_some(span)
}

fn redact_runs(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    let mut i = 0;
    while i < bytes.len() {
        if !is_run(bytes[i]) || (i > 0 && is_run(bytes[i - 1])) {
            i += 1;
            continue;
        }
        let end = run_until(bytes, i, |b| !is_run(b));
        let secret = jwt_end(bytes, i).or_else(|| is_long_secret(&bytes[i..end]).then_some(end));
        match secret {
            Some(stop) => {
                out.push_str(&text[copied..i]);
                out.push_str(REDACTED);
                copied = stop;
                i = stop;
            }
            None => i = end,
        }
    }
    out.push_str(&text[copied..]);
    out
}

fn jwt_end(bytes: &[u8], start: usize) -> Option<usize> {
    if !bytes[start..].starts_with(b"eyJ") {
        return None;
    }
    let mut i = start;
    for part in 0..3 {
        if part > 0 {
            if bytes.get(i).copied() != Some(b'.') {
                return None;
            }
            i += 1;
        }
        let end = run_until(bytes, i, |b| {
            !(b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        });
        if end == i {
            return None;
        }
        i = end;
    }
    Some(i)
}

fn is_long_secret(run: &[u8]) -> bool {
    run.len() >= 40 && run.iter().any(u8::is_ascii_digit)
}

fn starts_with_ci(bytes: &[u8], at: usize, key: &str) -> bool {
    bytes
        .get(at..at + key.len())
        .is_some_and(|candidate| candidate.eq_ignore_ascii_case(key.as_bytes()))
}

fn skip_separator(bytes: &[u8], mut i: usize) -> Option<usize> {
    if bytes.get(i).copied() == Some(b'"') {
        i += 1;
    }
    i = skip_spaces(bytes, i);
    if !matches!(bytes.get(i).copied(), Some(b'=' | b':')) {
        return None;
    }
    i = skip_spaces(bytes, i + 1);
    if bytes.get(i).copied() == Some(b'"') {
        i += 1;
    }
    Some(i)
}

fn skip_spaces(bytes: &[u8], mut i: usize) -> usize {
    while matches!(bytes.get(i).copied(), Some(b' ' | b'\t')) {
        i += 1;
    }
    i
}

fn run_until(bytes: &[u8], start: usize, stop: impl Fn(u8) -> bool) -> usize {
    let mut end = start;
    while end < bytes.len() && !stop(bytes[end]) {
        end += 1;
    }
    end
}

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn is_run(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=' | b'_' | b'-')
}

fn is_bearer_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'~' | b'+' | b'/' | b'=' | b'-')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacting_twice_changes_nothing() {
        let once =
            redact("refused access_token=eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.c2ln code: 123");
        assert_eq!(once, "refused access_token=[redacted] code: [redacted]");
        assert_eq!(redact(&once), once);
    }

    #[test]
    fn jwt_like_strings_are_redacted() {
        assert_eq!(
            redact("bad eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.c2ln_bmF0dXJl end"),
            "bad [redacted] end"
        );
    }

    #[test]
    fn long_base64_and_hex_runs_are_redacted_but_short_ones_are_kept() {
        let base64 = "Zm9vYmFyQUJDRGVGR0hJSktMTU5OUFFSU1RV0123456789+/";
        let hex = "0123456789abcdef0123456789abcdef0123456";
        assert_eq!(redact(&format!("a {base64} b")), "a [redacted] b");
        assert_eq!(redact(&format!("a {hex} b")), format!("a {hex} b"));
    }

    #[test]
    fn values_after_token_keys_are_redacted() {
        for (input, expected) in [
            (
                "login failed access_token=ABC123&user=me",
                "login failed access_token=[redacted]&user=me",
            ),
            (
                r#"{"refresh_token":"xyz"}"#,
                r#"{"refresh_token":"[redacted]"}"#,
            ),
            (r#"{"token": "abc"}"#, r#"{"token": "[redacted]"}"#),
            (
                r#"{"name":"Steve","accessToken":"abc"}"#,
                r#"{"name":"Steve","accessToken":"[redacted]"}"#,
            ),
            ("token=abc def", "token=[redacted] def"),
            (
                r#"{"refreshToken":"M.C5_BAY.0.U.-abc"}"#,
                r#"{"refreshToken":"[redacted]"}"#,
            ),
            (
                "minecraft_token=abc xstsToken: def",
                "minecraft_token=[redacted] xstsToken: [redacted]",
            ),
            (
                "Authorization: Bearer abc.def\nnext",
                "Authorization: [redacted]\nnext",
            ),
            ("Bearer abc.def", "Bearer [redacted]"),
            (
                "cannot open https://login.example/?state=1&code=M.R3_BAY.abc&x=2",
                "cannot open https://login.example/?state=1&code=[redacted]&x=2",
            ),
        ] {
            assert_eq!(redact(input), expected, "{input}");
        }
    }

    #[test]
    fn ordinary_messages_are_kept() {
        let text = "player Steve crashed at src/app.rs:1:1 with 5 tokens";
        assert_eq!(redact(text), text);
        let text = "unicode=1 error_code=5 codeword=x";
        assert_eq!(redact(text), text);
    }
}
