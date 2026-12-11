//! Recognizes the kinds of lines AsciiDoc gives meaning to, the way Asciidoctor does. Each
//! function takes a line that has had its trailing whitespace removed (see `trim_line_end`).

use std::borrow::Cow;

/// Removes the trailing whitespace Asciidoctor removes from every line it reads (Ruby's `rstrip`),
/// so removing it never changes what a document means.
pub(crate) fn trim_line_end(line: &str) -> &str {
  line.trim_end_matches([' ', '\t', '\r', '\n', '\u{b}', '\u{c}', '\0'])
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum BlockKind {
  /// `--`
  Open,
  /// `----`
  Listing,
  /// `....`
  Literal,
  /// `====`
  Example,
  /// `****`
  Sidebar,
  /// `____`
  Quote,
  /// `++++`
  Pass,
  /// `////`
  Comment,
  /// `|===`, `,===`, `:===` or `!===`
  Table,
  /// A Markdown style fenced code block (ex. ```` ```rust ````).
  Fenced,
}

impl BlockKind {
  /// Whether the block holds other blocks, as opposed to text that's shown as it is written.
  pub(crate) fn is_compound(self) -> bool {
    matches!(
      self,
      BlockKind::Open | BlockKind::Example | BlockKind::Sidebar | BlockKind::Quote
    )
  }
}

/// The line that opens a delimited block.
pub(crate) struct Delimiter<'a> {
  pub(crate) kind: BlockKind,
  /// The line that closes the block.
  pub(crate) terminator: &'a str,
  /// The language of a fenced code block (ex. `rust` for ```` ```rust ````).
  pub(crate) fence_language: Option<&'a str>,
}

/// Gets the delimited block a line opens, following Asciidoctor's `is_delimited_block?`.
///
/// A block is closed by the first line after it that is exactly the same as its opening line,
/// except a fenced code block, which is closed by a line of three backticks.
pub(crate) fn delimiter(line: &str) -> Option<Delimiter<'_>> {
  let bytes = line.as_bytes();
  if bytes.len() < 2 {
    return None;
  }
  if bytes.len() == 2 {
    return (line == "--").then_some(Delimiter {
      kind: BlockKind::Open,
      terminator: line,
      fence_language: None,
    });
  }
  if let Some(rest) = line.strip_prefix("```") {
    if rest.starts_with('`') {
      return None;
    }
    let language = rest.split(',').next().unwrap_or("").trim();
    return Some(Delimiter {
      kind: BlockKind::Fenced,
      terminator: "```",
      fence_language: (!language.is_empty()).then_some(language),
    });
  }
  if bytes.len() == 3 {
    return None;
  }
  let kind = match &bytes[..4] {
    b"----" => BlockKind::Listing,
    b"...." => BlockKind::Literal,
    b"====" => BlockKind::Example,
    b"****" => BlockKind::Sidebar,
    b"____" => BlockKind::Quote,
    b"++++" => BlockKind::Pass,
    b"////" => BlockKind::Comment,
    b"|===" | b",===" | b":===" | b"!===" => BlockKind::Table,
    _ => return None,
  };
  let tail = bytes[3];
  bytes[1..].iter().all(|byte| *byte == tail).then_some(Delimiter {
    kind,
    terminator: line,
    fence_language: None,
  })
}

/// A section title written with leading `=` or `#` characters (ex. `== Title`).
pub(crate) struct AtxSectionTitle<'a> {
  line: &'a str,
  pub(crate) marker: &'a str,
  pub(crate) text: &'a str,
}

impl<'a> AtxSectionTitle<'a> {
  pub(crate) fn level(&self) -> usize {
    self.marker.len() - 1
  }

  /// The title with a single space after its marker.
  pub(crate) fn format(&self) -> Cow<'a, str> {
    join_with_space(self.line, self.marker, self.text)
  }
}

/// Gets the section title on a line, following Asciidoctor's `AtxSectionTitleRx`.
pub(crate) fn atx_section_title(line: &str) -> Option<AtxSectionTitle<'_>> {
  let first = *line.as_bytes().first()?;
  if first != b'=' && first != b'#' {
    return None;
  }
  let marker_len = line.bytes().take_while(|byte| *byte == first).count();
  if marker_len > 6 {
    return None;
  }
  let rest = &line[marker_len..];
  let text = trim_line_start(rest);
  if text.len() == rest.len() || text.is_empty() {
    return None;
  }
  Some(AtxSectionTitle {
    line,
    marker: &line[..marker_len],
    text,
  })
}

/// Gets the level of a section title written over two lines, the second underlining the first
/// (ex. `Title` then `-----`), following Asciidoctor's `setext_section_title?`.
pub(crate) fn setext_section_level(line: &str, underline: &str) -> Option<usize> {
  let underline_char = underline.chars().next()?;
  let level = match underline_char {
    '=' => 0,
    '-' => 1,
    '~' => 2,
    '^' => 3,
    '+' => 4,
    _ => return None,
  };
  if !underline.chars().all(|c| c == underline_char)
    || line.is_empty()
    || line.starts_with('.')
    || !line.chars().any(is_word_char)
    || line.chars().count().abs_diff(underline.len()) >= 2
  {
    return None;
  }
  Some(level)
}

/// An attribute entry (ex. `:toc: left`).
pub(crate) struct AttributeEntry<'a> {
  line: &'a str,
  /// The name with its colons (ex. `:toc:`).
  pub(crate) head: &'a str,
  pub(crate) value: Option<&'a str>,
}

impl<'a> AttributeEntry<'a> {
  /// The entry with a single space between its name and value.
  pub(crate) fn format(&self) -> Cow<'a, str> {
    match self.value {
      Some(value) => join_with_space(self.line, self.head, value),
      None => Cow::Borrowed(self.head),
    }
  }

  /// The two characters that continue the value on the next line (` \` or ` +`), when it ends
  /// with them.
  pub(crate) fn continuation(&self) -> Option<&'static str> {
    let value = self.value?;
    [" \\", " +"]
      .into_iter()
      .find(|continuation| value.ends_with(continuation))
  }
}

/// Gets the attribute entry on a line, following Asciidoctor's `AttributeEntryRx`.
pub(crate) fn attribute_entry(line: &str) -> Option<AttributeEntry<'_>> {
  let rest = line.strip_prefix(':')?;
  let name = rest.strip_prefix('!').unwrap_or(rest);
  if !name.chars().next().is_some_and(is_word_char) {
    return None;
  }
  let head_len = line.len() - name.len() + name.find(':')? + 1;
  let (head, after) = line.split_at(head_len);
  if after.is_empty() {
    return Some(AttributeEntry {
      line,
      head,
      value: None,
    });
  }
  let value = trim_line_start(after);
  (value.len() < after.len()).then_some(AttributeEntry {
    line,
    head,
    value: Some(value),
  })
}

/// Whether the line is a block attribute line (ex. `[source,rust]`) or a block anchor (ex.
/// `[[install]]`), following Asciidoctor's `BlockAttributeLineRx`. Unlike most of the lines that
/// come before a block, it ends a paragraph.
pub(crate) fn is_block_attribute_line(line: &str) -> bool {
  is_attribute_list_line(line) || is_block_anchor(line)
}

/// Whether the line is a block attribute line, but not a block anchor.
pub(crate) fn is_attribute_list_line(line: &str) -> bool {
  let Some(inner) = line.strip_prefix('[').and_then(|line| line.strip_suffix(']')) else {
    return false;
  };
  match inner.chars().next() {
    None => true,
    Some(c) => is_word_char(c) || ".#%{,\"'".contains(c),
  }
}

/// Whether the line is a block anchor (ex. `[[install]]`), following Asciidoctor's
/// `BlockAnchorRx`.
pub(crate) fn is_block_anchor(line: &str) -> bool {
  let Some(inner) = line.strip_prefix("[[").and_then(|line| line.strip_suffix("]]")) else {
    return false;
  };
  if inner.is_empty() {
    return true;
  }
  let (id, reference_text) = match inner.split_once(',') {
    Some((id, reference_text)) => (id, Some(reference_text)),
    None => (inner, None),
  };
  let mut chars = id.chars();
  chars.next().is_some_and(|c| c.is_alphabetic() || c == '_' || c == ':')
    && chars.all(|c| is_word_char(c) || matches!(c, '-' | ':' | '.'))
    && reference_text.is_none_or(|text| !text.is_empty())
}

/// Whether the line is a block title (ex. `.Example`), following Asciidoctor's `BlockTitleRx`.
pub(crate) fn is_block_title(line: &str) -> bool {
  let Some(rest) = line.strip_prefix('.') else {
    return false;
  };
  let rest = rest.strip_prefix('.').unwrap_or(rest);
  rest.chars().next().is_some_and(|c| !matches!(c, ' ' | '\t' | '.'))
}

/// Gets the text of a line comment (ex. `hi` for `// hi`).
pub(crate) fn comment_text(line: &str) -> Option<&str> {
  (line.starts_with("//") && !line.starts_with("///")).then(|| line[2..].trim())
}

/// Whether the text of a comment is the given dprint directive (ex. `dprint-ignore`), optionally
/// followed by a reason.
pub(crate) fn is_dprint_directive(comment_text: &str, directive: &str) -> bool {
  comment_text.split_whitespace().next() == Some(directive)
}

/// Whether the line is a preprocessor directive that starts or ends a conditional block (ex.
/// `ifdef::env-github[]`), which Asciidoctor removes before it reads the blocks of the document.
///
/// A conditional with text in its brackets (ex. `ifdef::env-github[Text]`) isn't one, since it's
/// replaced with its text.
pub(crate) fn is_block_directive(line: &str) -> bool {
  if !line.ends_with(']') || !line.contains('[') {
    return false;
  }
  if line.starts_with("ifeval::") || line.starts_with("endif::") {
    return true;
  }
  (line.starts_with("ifdef::") || line.starts_with("ifndef::")) && line.ends_with("[]")
}

/// Gets the text of a conditional preprocessor directive with text in its brackets (ex. `Text` for
/// `ifdef::env-github[Text]`), which Asciidoctor replaces it with when its condition is met.
pub(crate) fn conditional_text(line: &str) -> Option<&str> {
  if !line.starts_with("ifdef::") && !line.starts_with("ifndef::") {
    return None;
  }
  let text = &line[line.find('[')? + 1..line.strip_suffix(']')?.len()];
  (!text.is_empty()).then_some(text)
}

/// Whether the line starts with a preprocessor directive, including an `include::`.
pub(crate) fn starts_with_directive(line: &str) -> bool {
  ["include::", "ifdef::", "ifndef::", "ifeval::", "endif::"]
    .iter()
    .any(|prefix| line.starts_with(prefix))
}

/// Whether the line is one of Asciidoctor's block macros (ex. `image::logo.png[]`), which is a
/// block of its own. Macros from extensions are left out, since without the extension the line
/// starts a paragraph.
pub(crate) fn is_block_macro(line: &str) -> bool {
  let Some(rest) = ["image::", "video::", "audio::", "toc::"]
    .iter()
    .find_map(|prefix| line.strip_prefix(prefix))
  else {
    return false;
  };
  let Some((target, _)) = rest.split_once('[') else {
    return false;
  };
  line.ends_with(']') && !target.starts_with([' ', '\t']) && !target.ends_with([' ', '\t'])
}

/// Whether the line is indented, which makes a paragraph literal.
pub(crate) fn is_indented(line: &str) -> bool {
  line.starts_with([' ', '\t'])
}

/// The marker and text of an unordered or ordered list item.
pub(crate) struct ListItem<'a> {
  line: &'a str,
  pub(crate) indent: &'a str,
  pub(crate) marker: &'a str,
  pub(crate) text: &'a str,
}

impl<'a> ListItem<'a> {
  /// The item with a single space after its marker. Its indentation is kept, since it can change
  /// which item the blocks attached to a list item below it belong to.
  pub(crate) fn format(&self) -> Cow<'a, str> {
    join_with_space(
      self.line,
      &self.line[..self.indent.len() + self.marker.len()],
      self.text,
    )
  }
}

/// Gets the unordered (ex. `* item`) or ordered (ex. `. item` or `1. item`) list item on a line,
/// following Asciidoctor's `UnorderedListRx` and `OrderedListRx`, except that any number of `*` or
/// `.` is a marker, like Asciidoctor.js reads them.
pub(crate) fn list_item(line: &str) -> Option<ListItem<'_>> {
  let trimmed = trim_line_start(line);
  [unordered_marker_len(trimmed), ordered_marker_len(trimmed)]
    .into_iter()
    .flatten()
    .find_map(|marker_len| {
      let rest = &trimmed[marker_len..];
      let text = trim_line_start(rest);
      (text.len() < rest.len() && !text.is_empty()).then_some(ListItem {
        line,
        indent: &line[..line.len() - trimmed.len()],
        marker: &trimmed[..marker_len],
        text,
      })
    })
}

/// Whether the line starts any kind of list item, following Asciidoctor's `AnyListRx`, which ends a
/// paragraph within a list.
pub(crate) fn is_any_list_item(line: &str) -> bool {
  let trimmed = trim_line_start(line);
  let marker_len = match trimmed.chars().next() {
    Some(c @ ('*' | '.')) => Some(trimmed.chars().take_while(|other| *other == c).count()),
    Some(c @ ('-' | '\u{2022}')) => Some(c.len_utf8()),
    _ => ordered_marker_len(trimmed),
  };
  marker_len.is_some_and(|marker_len| trimmed[marker_len..].starts_with([' ', '\t']))
    || description_list_item(line).is_some()
    || is_callout_list_item(line)
}

/// Gets whether the line starts a description list item (ex. `term:: definition`), following
/// Asciidoctor's `DescriptionListRx`, returning whether it has a definition after its marker.
pub(crate) fn description_list_item(line: &str) -> Option<bool> {
  if line.starts_with("//") && !line.starts_with("///") {
    return None;
  }
  let trimmed = trim_line_start(line);
  let first = trimmed.chars().next()?;
  let bytes = trimmed.as_bytes();
  // only a `:` or `;` can start the marker, so the line is searched for those
  memchr::memchr2_iter(b':', b';', &bytes[first.len_utf8()..]).find_map(|offset| {
    let index = first.len_utf8() + offset;
    let marker_len = match &bytes[index..] {
      [b':', b':', ..] => (2..=4)
        .take_while(|len| bytes.get(index + len - 1) == Some(&b':'))
        .find(|len| matches!(bytes.get(index + len), None | Some(b' ' | b'\t')))?,
      [b';', b';', ..] if matches!(bytes.get(index + 2), None | Some(b' ' | b'\t')) => 2,
      _ => return None,
    };
    Some(!trim_line_start(&trimmed[index + marker_len..]).is_empty())
  })
}

/// Whether the line starts a callout list item (ex. `<1> explanation`).
pub(crate) fn is_callout_list_item(line: &str) -> bool {
  let Some((number, rest)) = line.strip_prefix('<').and_then(|line| line.split_once('>')) else {
    return false;
  };
  (number == "." || !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()))
    && rest.starts_with([' ', '\t'])
    && !trim_line_start(rest).is_empty()
}

/// Whether the line ends with a callout (ex. `<1>` or `// <1>`), which refers to a callout list
/// item below the block.
pub(crate) fn ends_with_callout(line: &str) -> bool {
  let line = line.trim_end();
  let inner = if let Some(rest) = line.strip_suffix("-->") {
    rest.rfind("<!--").map(|index| &rest[index + 4..])
  } else if let Some(rest) = line.strip_suffix('>') {
    rest.rfind('<').map(|index| rest[index + 1..].trim_start_matches('!'))
  } else {
    None
  };
  inner.is_some_and(|inner| inner == "." || !inner.is_empty() && inner.bytes().all(|byte| byte.is_ascii_digit()))
}

/// Whether the line is a thematic break (ex. `'''` or `* * *`) or a page break (`<<<`), which
/// are checked for before list items.
pub(crate) fn is_break(line: &str) -> bool {
  let bytes = line.as_bytes();
  if bytes.len() >= 3 && (bytes.iter().all(|byte| *byte == b'\'') || bytes.iter().all(|byte| *byte == b'<')) {
    return true;
  }
  // markdown: `^ {0,3}([-*_])( *)\1\2\1$`
  let leading_spaces = bytes.iter().take_while(|byte| **byte == b' ').count();
  if leading_spaces > 3 {
    return false;
  }
  let rest = &bytes[leading_spaces..];
  let Some(&c) = rest.first() else {
    return false;
  };
  if !matches!(c, b'-' | b'*' | b'_') {
    return false;
  }
  let spaces = rest[1..].iter().take_while(|byte| **byte == b' ').count();
  rest.len() == 3 + spaces * 2
    && rest[1 + spaces] == c
    && rest[2 + spaces..2 + spaces * 2].iter().all(|byte| *byte == b' ')
    && rest[2 + spaces * 2] == c
}

fn unordered_marker_len(text: &str) -> Option<usize> {
  let c = text.chars().next()?;
  let max = match c {
    '-' => 1,
    '*' => usize::MAX,
    '\u{2022}' => 5,
    _ => return None,
  };
  let count = text.chars().take_while(|other| *other == c).count();
  (count <= max).then_some(count * c.len_utf8())
}

fn ordered_marker_len(text: &str) -> Option<usize> {
  let bytes = text.as_bytes();
  let first = *bytes.first()?;
  if first == b'.' {
    return Some(bytes.iter().take_while(|byte| **byte == b'.').count());
  }
  let digits = bytes.iter().take_while(|byte| byte.is_ascii_digit()).count();
  if digits > 0 {
    return (bytes.get(digits) == Some(&b'.')).then_some(digits + 1);
  }
  if first.is_ascii_alphabetic() && bytes.get(1) == Some(&b'.') {
    return Some(2);
  }
  let numerals = bytes
    .iter()
    .take_while(|byte| matches!(byte, b'I' | b'V' | b'X' | b'i' | b'v' | b'x'))
    .count();
  (numerals > 0 && bytes.get(numerals) == Some(&b')')).then_some(numerals + 1)
}

/// Joins the text before and after a space, borrowing the line when it's already that.
fn join_with_space<'a>(line: &'a str, before: &str, after: &str) -> Cow<'a, str> {
  if line.len() == before.len() + 1 + after.len() && line.as_bytes()[before.len()] == b' ' {
    Cow::Borrowed(line)
  } else {
    Cow::Owned(format!("{before} {after}"))
  }
}

fn trim_line_start(text: &str) -> &str {
  text.trim_start_matches([' ', '\t'])
}

fn is_word_char(c: char) -> bool {
  c.is_alphanumeric() || c == '_'
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn finds_delimiters() {
    for (line, kind) in [
      ("--", BlockKind::Open),
      ("----", BlockKind::Listing),
      ("--------", BlockKind::Listing),
      ("....", BlockKind::Literal),
      ("====", BlockKind::Example),
      ("****", BlockKind::Sidebar),
      ("____", BlockKind::Quote),
      ("++++", BlockKind::Pass),
      ("////", BlockKind::Comment),
      ("|===", BlockKind::Table),
      ("|=====", BlockKind::Table),
      (",===", BlockKind::Table),
      ("```", BlockKind::Fenced),
      ("```rust", BlockKind::Fenced),
    ] {
      assert_eq!(delimiter(line).map(|delimiter| delimiter.kind), Some(kind), "{line}");
    }
    for line in [
      "-", "---", "-----x", "````", "==", "===", "|==", "|=-=", " ----", "~~~~", "--x",
    ] {
      assert!(delimiter(line).is_none(), "{line}");
    }
    let fenced = delimiter("```rust,linenums").unwrap();
    assert_eq!(fenced.fence_language, Some("rust"));
    assert_eq!(fenced.terminator, "```");
  }

  #[test]
  fn finds_section_titles() {
    assert_eq!(atx_section_title("==   Title").unwrap().format(), "== Title");
    assert_eq!(atx_section_title("= Title").unwrap().level(), 0);
    assert_eq!(atx_section_title("###### Title").unwrap().level(), 5);
    for line in ["==Title", "==", "== ", "======= Title", "-- Title"] {
      assert!(atx_section_title(line).is_none(), "{line}");
    }
    assert_eq!(setext_section_level("Title", "-----"), Some(1));
    assert_eq!(setext_section_level("Title", "====="), Some(0));
    assert_eq!(setext_section_level("Title", "======"), Some(0));
    assert_eq!(setext_section_level("Title", "=========="), None);
    assert_eq!(setext_section_level(".Title", "======"), None);
    assert_eq!(setext_section_level("!!!!", "----"), None);
  }

  #[test]
  fn finds_attribute_entries() {
    let entry = attribute_entry(":toc:   left").unwrap();
    assert_eq!(entry.format(), ":toc: left");
    assert_eq!(attribute_entry(":toc:").unwrap().format(), ":toc:");
    assert_eq!(attribute_entry(":!toc:").unwrap().format(), ":!toc:");
    assert_eq!(attribute_entry(":toc!:").unwrap().format(), ":toc!:");
    assert_eq!(attribute_entry(":a b: c").unwrap().format(), ":a b: c");
    for line in [":toc:left", "::", ": toc: left", ":-toc: left", "toc: left"] {
      assert!(attribute_entry(line).is_none(), "{line}");
    }
    assert_eq!(attribute_entry(":a: b \\").unwrap().continuation(), Some(" \\"));
    assert_eq!(attribute_entry(":a: b +").unwrap().continuation(), Some(" +"));
    assert_eq!(attribute_entry(":a: b\\").unwrap().continuation(), None);
  }

  #[test]
  fn finds_block_metadata() {
    for line in [
      "[source,rust]",
      "[]",
      "[#id.role]",
      "[.role]",
      "[%header]",
      "[\"quoted\"]",
    ] {
      assert!(is_block_attribute_line(line), "{line}");
    }
    for line in ["[ source]", "[source", "[-x]", "[[1]]"] {
      assert!(!is_block_attribute_line(line), "{line}");
    }
    assert!(is_block_attribute_line("[[id]]"));
    assert!(!is_attribute_list_line("[[id]]"));
    for line in ["[[id]]", "[[]]", "[[a-b:c.d]]", "[[id,Reference Text]]"] {
      assert!(is_block_anchor(line), "{line}");
    }
    for line in ["[[1id]]", "[[a b]]", "[[id,]]", "[id]"] {
      assert!(!is_block_anchor(line), "{line}");
    }
    for line in [".Title", "..Title", ".5 is a number"] {
      assert!(is_block_title(line), "{line}");
    }
    for line in [". item", "....", "...", "."] {
      assert!(!is_block_title(line), "{line}");
    }
  }

  #[test]
  fn finds_list_items() {
    let item = list_item("  *   item").unwrap();
    assert_eq!(item.format(), "  * item");
    for (line, marker) in [
      ("- item", "-"),
      ("***** item", "*****"),
      ("****** item", "******"),
      ("...... item", "......"),
      ("\u{2022} item", "\u{2022}"),
      (". item", "."),
      ("..... item", "....."),
      ("12. item", "12."),
      ("b. item", "b."),
      ("iv) item", "iv)"),
    ] {
      assert_eq!(list_item(line).map(|item| item.marker), Some(marker), "{line}");
    }
    for line in [
      "*item",
      "\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022} item",
      "-- item",
      "**bold**",
      "1) item",
      "ab. item",
      "*",
    ] {
      assert!(list_item(line).is_none(), "{line}");
    }

    for (line, has_definition) in [
      ("term:: definition", true),
      ("term::", false),
      ("term:::", false),
      ("term;; definition", true),
      ("a:::: b", true),
      ("a::b:: c", true),
    ] {
      assert_eq!(description_list_item(line), Some(has_definition), "{line}");
    }
    for line in ["text", "a::b", "// comment:: text", "::"] {
      assert_eq!(description_list_item(line), None, "{line}");
    }
    assert!(is_callout_list_item("<1> callout"));
    for line in ["****** item", "...... item", "- item", "1. item", "term:: x", "<1> x"] {
      assert!(is_any_list_item(line), "{line}");
    }
    for line in ["text", "*item", "-- item"] {
      assert!(!is_any_list_item(line), "{line}");
    }
    assert!(!is_callout_list_item("<1>text"));
  }

  #[test]
  fn finds_block_directives() {
    for line in [
      "ifdef::x[]",
      "ifndef::x,y[]",
      "ifeval::[{x} > 1]",
      "endif::[]",
      "endif::x[]",
    ] {
      assert!(is_block_directive(line), "{line}");
    }
    for line in ["ifdef::x[Text]", "include::a.adoc[]", "ifdef::x", "\\ifdef::x[]"] {
      assert!(!is_block_directive(line), "{line}");
    }
    assert_eq!(conditional_text("ifdef::x[Text]"), Some("Text"));
    assert_eq!(conditional_text("ifndef::x,y[a [b]]"), Some("a [b]"));
    assert_eq!(conditional_text("ifdef::x[]"), None);
    assert_eq!(conditional_text("endif::x[Text]"), None);
  }

  #[test]
  fn finds_block_macros() {
    for line in [
      "image::logo.png[]",
      "image::logo.png[Logo, 100]",
      "toc::[]",
      "video::a b.mp4[]",
    ] {
      assert!(is_block_macro(line), "{line}");
    }
    for line in [
      "image:logo.png[]",
      "image:: logo.png[]",
      "plantuml::a.puml[]",
      "include::a.adoc[]",
      "toc::[] x",
    ] {
      assert!(!is_block_macro(line), "{line}");
    }
  }

  #[test]
  fn borrows_formatted_lines() {
    assert!(matches!(
      atx_section_title("== Title").unwrap().format(),
      Cow::Borrowed(_)
    ));
    assert!(matches!(
      atx_section_title("==  Title").unwrap().format(),
      Cow::Owned(_)
    ));
    assert!(matches!(list_item("  * item").unwrap().format(), Cow::Borrowed(_)));
    assert!(matches!(list_item("  *\titem").unwrap().format(), Cow::Owned(_)));
    assert!(matches!(
      attribute_entry(":toc: left").unwrap().format(),
      Cow::Borrowed(_)
    ));
    assert!(matches!(attribute_entry(":toc:").unwrap().format(), Cow::Borrowed(_)));
    assert!(matches!(
      attribute_entry(":toc:  left").unwrap().format(),
      Cow::Owned(_)
    ));
  }

  #[test]
  fn finds_callouts() {
    for line in ["let x = 1; // <1>", "x <.>", "<!--1-->", "x # <12>", "x <!1>"] {
      assert!(ends_with_callout(line), "{line}");
    }
    for line in ["Vec<T>", "a < b", "<>", "x <1> y"] {
      assert!(!ends_with_callout(line), "{line}");
    }
  }

  #[test]
  fn finds_breaks() {
    for line in ["'''", "''''", "<<<", "---", "***", "___", "- - -", "*  *  *", "   ***"] {
      assert!(is_break(line), "{line}");
    }
    for line in ["''", "----", "* * * *", "*  * *", "    ***", "-*-"] {
      assert!(!is_break(line), "{line}");
    }
  }
}
