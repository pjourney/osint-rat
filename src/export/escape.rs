//! Escaping helpers for GraphML, CSV, and HTML export (zero new crates).

/// Escapes text for XML 1.0 attribute/element content and strips illegal control characters.
pub fn escape_xml(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if is_illegal_xml_char(c) => {
                // Drop illegal XML 1.0 controls; keep tab/LF/CR.
            }
            c => out.push(c),
        }
    }
    out
}

fn is_illegal_xml_char(ch: char) -> bool {
    let code = ch as u32;
    matches!(code, 0x00..=0x08 | 0x0B | 0x0C | 0x0E..=0x1F)
}

/// Escapes a CSV field per RFC 4180 (quote when needed; double internal quotes).
pub fn escape_csv_field(input: &str) -> String {
    let needs_quotes = input.contains([',', '"', '\n', '\r']);
    if !needs_quotes {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len() + 2);
    out.push('"');
    for ch in input.chars() {
        if ch == '"' {
            out.push_str("\"\"");
        } else {
            out.push(ch);
        }
    }
    out.push('"');
    out
}

/// Escapes text for HTML element/attribute content (XSS-safe for untrusted strings).
pub fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xml_escapes_hostile_and_strips_controls() {
        let input = "<script>&\"'\x00\x01\x08ok\t\n";
        let actual = escape_xml(input);
        assert_eq!(actual, "&lt;script&gt;&amp;&quot;&apos;ok\t\n");
        assert!(!actual.contains('\u{0}'));
    }

    #[test]
    fn csv_quotes_commas_quotes_and_newlines() {
        assert_eq!(escape_csv_field("plain"), "plain");
        assert_eq!(escape_csv_field("a,b"), "\"a,b\"");
        assert_eq!(escape_csv_field("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(escape_csv_field("line\nbreak"), "\"line\nbreak\"");
    }

    #[test]
    fn html_escapes_xss_payload() {
        let actual = escape_html("<img src=x onerror=\"alert('xss')\">&");
        assert_eq!(
            actual,
            "&lt;img src=x onerror=&quot;alert(&#39;xss&#39;)&quot;&gt;&amp;"
        );
    }
}
