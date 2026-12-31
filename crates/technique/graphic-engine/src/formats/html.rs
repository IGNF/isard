//! The HTML found in what files and servers say of their data (a tileset's credits), reduced to its text.

/// HTML reduced to its text, escaped: credits from a file's metadata or a server's answer cannot run in the page. Its
/// tags are dropped, its entities `&amp;`, `&lt;`, `&gt;`, `&quot;`, `&copy;` and `&#<n>;` kept, any other `&`, `<` or
/// `>` escaped
#[must_use]
pub fn plain_text(html: &str) -> String {
    let mut text = String::with_capacity(html.len());
    let mut rest = html;

    // The tags dropped: from a `<` to the next `>`; a `<` without one is text
    while let Some(start) = rest.find('<') {
        let Some(end) = rest[start..].find('>') else { break };

        text.push_str(&rest[..start]);
        rest = &rest[start + end + 1..];
    }
    text.push_str(rest);

    let mut out = String::with_capacity(text.len());

    for (i, c) in text.char_indices() {
        match c {
            '&' if is_entity(&text[i..]) => out.push('&'),
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            c => out.push(c),
        }
    }

    out
}

/// Whether `text` starts with one of the entities `plain_text` keeps
fn is_entity(text: &str) -> bool {
    let named = ["&amp;", "&lt;", "&gt;", "&quot;", "&copy;"];
    let numeric = text.strip_prefix("&#").is_some_and(|rest| {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();

        digits > 0 && rest[digits..].starts_with(';')
    });

    numeric || named.iter().any(|entity| text.starts_with(entity))
}

#[cfg(test)]
mod tests {
    use super::plain_text;

    #[test]
    fn credits_lose_their_tags_and_keep_their_entities() {
        assert_eq!(
            plain_text("<a href=\"x\">© OSM</a> &copy; A&B <script>x</script> 1 < 2"),
            "© OSM &copy; A&amp;B x 1 &lt; 2"
        );
        assert_eq!(
            plain_text("&#169; &quot;IGN&quot; a > b"),
            "&#169; &quot;IGN&quot; a &gt; b"
        );
    }
}
