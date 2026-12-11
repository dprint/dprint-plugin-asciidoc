use dprint_core::configuration::resolve_new_line_kind;
use dprint_core::plugins::is_same_text;

use crate::configuration::Configuration;
use crate::generation::generate;
use crate::syntax::comment_text;
use crate::syntax::is_dprint_directive;
use crate::syntax::trim_line_end;

/// Formats the text of an AsciiDoc file, returning `None` when it's already formatted.
///
/// `format_code_block` is given the language (ex. `rust`) and text of each source code block, and
/// returns its formatted text, or `None` to leave it as it is.
pub fn format_text(
  text: &str,
  config: &Configuration,
  mut format_code_block: impl FnMut(&str, &str) -> Option<String>,
) -> Option<String> {
  let body = strip_bom(text);
  let mut lines = body.split('\n').map(trim_line_end).collect::<Vec<_>>();
  if body.ends_with('\n') {
    lines.pop();
  }
  if is_ignored_file(&lines) {
    return None;
  }

  let new_line = resolve_new_line_kind(body, config.new_line_kind);
  let mut result = String::with_capacity(body.len());
  for line in generate(&lines, &mut format_code_block) {
    result.push_str(&line);
    result.push_str(new_line);
  }
  if is_same_text(&result, text) {
    None
  } else {
    Some(result)
  }
}

/// Whether a `// dprint-ignore-file` comment is among the comments at the top of the file.
fn is_ignored_file(lines: &[&str]) -> bool {
  lines
    .iter()
    .filter(|line| !line.is_empty())
    .map_while(|line| comment_text(line))
    .any(|comment| is_dprint_directive(comment, "dprint-ignore-file"))
}

fn strip_bom(text: &str) -> &str {
  text.strip_prefix('\u{FEFF}').unwrap_or(text)
}
