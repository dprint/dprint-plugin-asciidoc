use std::borrow::Cow;
use std::ops::Range;

use crate::syntax::*;

/// Formats a code block, given its language (ex. `rust`) and text, returning `None` to leave it
/// as it is.
pub(crate) type FormatCodeBlock<'f> = dyn FnMut(&str, &str) -> Option<String> + 'f;

/// Formats the lines of a document, which have had their trailing whitespace removed.
///
/// AsciiDoc gives meaning to almost every line, so this follows how Asciidoctor reads the blocks
/// of a document and only changes what it reads the same either way. Paragraph text, the contents
/// of verbatim blocks and tables, and anything it isn't sure about are kept as they were.
pub(crate) fn generate<'a>(lines: &[&'a str], format_code_block: &mut FormatCodeBlock) -> Vec<Cow<'a, str>> {
  let mut generator = Generator {
    lines,
    format_code_block,
    writer: Writer::default(),
  };
  generator.format_container(0..lines.len(), true);
  generator.writer.lines
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
  /// The next line starts a block, or comes before one (ex. a block attribute line).
  BlockStart,
  /// Within the lines after the document title, having read the given number of lines that
  /// aren't attribute entries or comments (the author and revision lines).
  Header { other_lines: u8 },
  /// Within the text of a paragraph or of a list item.
  Text { list: bool },
  /// Within a paragraph whose lines are shown as they're written (ex. a `[source]` paragraph),
  /// which only a blank line ends, or within a list, a list item or a `+` line.
  Verbatim { list: bool },
}

struct ContainerState<'a> {
  mode: Mode,
  /// The block attribute lines and anchors for the next block.
  pending_attributes: Vec<&'a str>,
  /// Whether a `// dprint-ignore` comment applies to the next block.
  ignore_next: bool,
  /// Whether the current block is left as it is, until the next blank line.
  ignore_active: bool,
  /// Whether the blocks are within a list item, where a section title can't start, until the next
  /// blank line.
  in_list: bool,
  /// Whether the next blank lines are kept as they are.
  keep_blank_lines: bool,
  /// Whether the line just written was a `+` that attaches a block to a list item.
  wrote_continuation: bool,
  /// Whether the current block is a literal paragraph attached to a list item after a blank line,
  /// which a delimited block within it can't go past the end of.
  attached_literal: bool,
  /// Whether the last line was a `+` that attaches the next block to a list item, where the number
  /// of blank lines after it decides whether the block is attached.
  after_continuation: bool,
  /// Whether a description list may continue, and whether the definition of its last term has
  /// anything in it yet. Until it ends, the number of blank lines decides what's attached to it.
  description_list: Option<bool>,
  /// Whether a description list was attached to a list item, which then holds the blocks after it
  /// even after blank lines.
  attached_description_list: bool,
  /// The marker of the last unordered or ordered list item (ex. `*`).
  list_marker: Option<&'a str>,
  /// Whether the blank lines before the next block came after a list, which an item can continue.
  after_list: bool,
  seen_block: bool,
}

impl ContainerState<'_> {
  /// Starts a block, returning whether it's ignored and whether it's the first one.
  fn begin_block(&mut self) -> (bool, bool) {
    if self.ignore_next {
      self.ignore_next = false;
      self.ignore_active = true;
    }
    let is_first = !self.seen_block;
    self.seen_block = true;
    (self.ignore_active, is_first)
  }
}

struct Generator<'a, 'c, 'f> {
  lines: &'c [&'a str],
  format_code_block: &'c mut FormatCodeBlock<'f>,
  writer: Writer<'a>,
}

impl<'a> Generator<'a, '_, '_> {
  /// Formats the lines of the document, when `top_level`, or of a delimited block that holds
  /// other blocks (ex. an example block).
  fn format_container(&mut self, range: Range<usize>, top_level: bool) {
    let mut state = ContainerState {
      mode: Mode::BlockStart,
      pending_attributes: Vec::new(),
      ignore_next: false,
      ignore_active: false,
      in_list: false,
      after_continuation: false,
      attached_literal: false,
      keep_blank_lines: false,
      wrote_continuation: false,
      description_list: None,
      attached_description_list: false,
      list_marker: None,
      after_list: false,
      seen_block: !top_level,
    };
    let end = range.end;
    let mut index = range.start;
    while index < end {
      let line = self.lines[index];
      if line.is_empty() {
        state.after_list |=
          state.in_list || matches!(state.mode, Mode::Text { list: true } | Mode::Verbatim { list: true });
        let next = (index..end).find(|&line_index| !self.lines[line_index].is_empty());
        let list_continues = state.attached_description_list
          || match state.description_list {
            Some(has_definition) => !has_definition || next.is_some_and(|next| !ends_list(self.lines[next])),
            None => false,
          };
        let keep_blank_lines = std::mem::take(&mut state.keep_blank_lines);
        if let Some(next) = next.filter(|_| state.after_continuation || keep_blank_lines || list_continues) {
          // the blank lines are kept as they are, since how many there are decides what's attached
          // to the list item
          for _ in index..next {
            self.writer.line("");
          }
          state.mode = Mode::BlockStart;
          state.ignore_active = false;
          state.in_list = true;
          index = next;
          continue;
        }
        state.description_list = None;
        state.list_marker = None;
        state.attached_literal = false;
        self.writer.blank();
        state.mode = Mode::BlockStart;
        state.ignore_active = false;
        state.in_list = false;
        index += 1;
        continue;
      }
      let reads_items = matches!(state.mode, Mode::BlockStart | Mode::Text { list: true });
      if let Some(has_definition) = description_list_item(line).filter(|_| reads_items) {
        state.description_list = Some(has_definition);
        state.attached_description_list |= state.in_list && state.mode == Mode::BlockStart;
      } else if state.description_list == Some(false) && line != "+" && !comes_before_block(line) {
        state.description_list = Some(true);
      }
      index = match state.mode {
        Mode::BlockStart => self.block_start_line(index, end, top_level, &mut state),
        Mode::Header { other_lines } => self.header_line(index, end, other_lines, &mut state),
        Mode::Text { list } => self.text_line(index, end, list, &mut state),
        Mode::Verbatim { list } => self.verbatim_line(index, list, &mut state),
      };
      // the blank lines after the lines that come before a block (ex. a block title) are attached
      // like the ones right after the `+`
      let wrote_continuation = std::mem::take(&mut state.wrote_continuation);
      state.after_continuation = wrote_continuation
        || index
          .checked_sub(1)
          .is_some_and(|last| state.after_continuation && comes_before_block(self.lines[last]));
    }
  }

  /// Formats the line at the start of a block, returning the index of the next line to format.
  fn block_start_line(&mut self, index: usize, end: usize, top_level: bool, state: &mut ContainerState<'a>) -> usize {
    let line = self.lines[index];
    if let Some(comment) = comment_text(line) {
      if is_dprint_directive(comment, "dprint-ignore-start") {
        let next = self.ignored_range(index, end);
        // comments are dropped from paragraphs, so a paragraph can continue after the range
        if next - index > 2 && !self.lines[next - 2].is_empty() {
          state.mode = Mode::Text { list: false };
        }
        return next;
      }
      if is_dprint_directive(comment, "dprint-ignore") {
        state.ignore_next = true;
      }
      self.writer.line(line);
      return index + 1;
    }
    if is_block_directive(line) {
      // what the block after it starts with depends on the condition, so it's left as it is
      self.writer.line(line);
      state.ignore_next = true;
      return index + 1;
    }
    if let Some(delimiter) = delimiter(line) {
      // a comment block comes before a block like a line comment does
      if delimiter.kind == BlockKind::Comment {
        return self.delimited_block(index, end, delimiter, &[], true);
      }
      let (ignore, _) = state.begin_block();
      let attributes = std::mem::take(&mut state.pending_attributes);
      return self.delimited_block(index, end, delimiter, &attributes, ignore);
    }
    if is_block_attribute_line(line) || is_block_title(line) {
      state.pending_attributes.push(line);
      self.writer.line(line);
      return index + 1;
    }
    if let Some(entry) = attribute_entry(line).filter(|_| !state.in_list) {
      let ignore = state.ignore_next || state.ignore_active;
      return self.attribute_entry(index, end, entry, ignore, state);
    }
    if line == "+" && (state.after_list || state.in_list && index > 0 && !matches!(self.lines[index - 1], "+" | "")) {
      // attaches another block to the list item
      self.writer.line(line);
      state.after_list = false;
      state.in_list = true;
      state.wrote_continuation = true;
      return index + 1;
    }

    let (ignore, is_first) = state.begin_block();
    let attributes = std::mem::take(&mut state.pending_attributes);
    let after_list = std::mem::take(&mut state.after_list);
    let styles = Styles::new(&attributes);
    // an indented block after the blank lines after a list is attached to its last item
    if after_list && is_indented(line) {
      state.in_list = true;
      state.attached_literal = !is_any_list_item(line);
    }
    // Asciidoctor looks for a section title before anything else, whatever the block's style
    if !state.in_list && (styles.is_discrete || top_level) {
      let title = if let Some(title) = atx_section_title(line) {
        self.writer.line(if ignore {
          Cow::Borrowed(line)
        } else {
          Cow::Owned(title.format())
        });
        Some((index + 1, title.level()))
      } else if let Some((underline, level)) = self.setext_underline(index, end)
        // a list item is read before a discrete title
        && !(styles.is_discrete && is_any_list_item(line))
      {
        if underline > index + 1 {
          // whether it's a title depends on the conditionals between it and its underline
          self.writer.line(line);
          state.mode = Mode::Text { list: false };
          state.ignore_active = true;
          return index + 1;
        }
        self.writer.line(line);
        self.writer.line(self.lines[underline]);
        Some((underline + 1, level))
      } else {
        None
      };
      if let Some((next, level)) = title {
        if level > 0 || !is_first || !top_level {
          state.mode = Mode::BlockStart;
          return next;
        }
        if attributes.is_empty() {
          state.mode = Mode::Header { other_lines: 0 };
          return next;
        }
        // Asciidoctor reads the lines after it as the header after an attribute line, but not
        // after a block title, so they're kept as they are
        return self.unchanged_header_end(next, end, state);
      }
      // the text of a conditional (ex. `ifdef::x[Title]`) and the line after it can be a title
      if let Some(text) = conditional_text(line)
        && index + 1 < end
        && setext_section_level(text, self.lines[index + 1]).is_some()
      {
        self.writer.line(line);
        self.writer.line(self.lines[index + 1]);
        // whether it's the document's title depends on the condition
        state.mode = Mode::Text { list: false };
        state.ignore_active = true;
        return index + 2;
      }
    }

    // an indented block after the blank lines after a list is attached to its last item
    if styles.is_verbatim_paragraph {
      self.writer.line(line);
      state.mode = Mode::Verbatim { list: state.in_list };
    } else if is_block_macro(line) && !is_indented(line) && !state.in_list && !after_list {
      // Asciidoctor reads a block macro before the block's style, except within a list
      self.writer.line(line);
    } else if !styles.allow_formatting
      || (state.in_list || after_list) && !attributes.is_empty()
      // within a list item, an attribute entry is the text of a paragraph
      || state.in_list && attribute_entry(line).is_some()
      || is_break(line) && (state.in_list || after_list && is_any_list_item(line))
    {
      // ex. a block with a style that's within a list, where it isn't known how Asciidoctor reads
      // it, or a thematic break within a list, which is text or, after one, an item (ex. `- - -`)
      self.writer.line(line);
      let list = is_any_list_item(line);
      state.mode = Mode::Text { list };
      // a list is still a list with a style (ex. `[comment]`), but it's left as it is
      state.ignore_active |= list;
    } else if is_break(line) {
      self.writer.line(line);
    } else if let Some(item) = list_item(line) {
      self.writer.line(self.format_list_item(index, end, &item, ignore));
      state.list_marker = Some(item.marker);
      state.mode = Mode::Text { list: true };
    } else if is_callout_list_item(line) || description_list_item(line).is_some() {
      self.writer.line(line);
      state.mode = Mode::Text { list: true };
    } else {
      // a paragraph, a literal paragraph, an include directive...
      self.writer.line(line);
      state.mode = Mode::Text { list: false };
    }
    index + 1
  }

  /// Formats a line after the document title. Like Asciidoctor, the header is the attribute entries
  /// and comments after the title, with an author line and a revision line among them, and the
  /// document's first block can start on the line after it.
  fn header_line(&mut self, index: usize, end: usize, other_lines: u8, state: &mut ContainerState<'a>) -> usize {
    let line = self.lines[index];
    if let Some(delimiter) = delimiter(line).filter(|delimiter| delimiter.kind == BlockKind::Comment) {
      return self.delimited_block(index, end, delimiter, &[], true);
    }
    if comment_text(line).is_some() || is_block_directive(line) {
      self.writer.line(line);
      return index + 1;
    }
    if comment_text(line).is_none()
      && let Some(entry) = attribute_entry(line)
    {
      let has_continuation = entry.continuation().is_some();
      let ignore = state.ignore_active;
      let next = self.attribute_entry(index, end, entry, ignore, state);
      if has_continuation {
        // after a value that continues onto the next line, Asciidoctor drops the line after the
        // value from the header, so how many blank lines follow it changes what's dropped
        return self.unchanged_header_end(next, end, state);
      }
      return next;
    }
    if other_lines == 2 {
      state.mode = Mode::BlockStart;
      return index;
    }
    // the author or revision line
    self.writer.line(line);
    state.mode = Mode::Header {
      other_lines: other_lines + 1,
    };
    index + 1
  }

  /// Formats a line after the first line of a paragraph or list item.
  fn text_line(&mut self, index: usize, end: usize, list: bool, state: &mut ContainerState<'a>) -> usize {
    let line = self.lines[index];
    if is_block_directive(line) {
      // the lines after it may or may not be part of the block, so the rest of it is left as it is
      self.writer.line(line);
      state.ignore_active = true;
      return index + 1;
    }
    // these end a paragraph or the text of a list item
    if let Some(delimiter) = delimiter(line) {
      state.mode = Mode::BlockStart;
      state.in_list |= list;
      if state.attached_literal {
        // the list item ends the block at the next blank line, before its closing line
        let block_end = (index..end)
          .find(|&line_index| self.lines[line_index].is_empty())
          .unwrap_or(end);
        for line_index in index..block_end {
          self.writer.line(self.lines[line_index]);
        }
        // the blank lines after it are kept, since it isn't known what they're within
        state.keep_blank_lines = true;
        return block_end;
      }
      return self.delimited_block(index, end, delimiter, &[], state.ignore_active);
    }
    if is_block_attribute_line(line) {
      state.mode = Mode::BlockStart;
      state.in_list |= list;
      return index;
    }
    if line == "+" {
      self.writer.line(line);
      if list {
        state.mode = Mode::BlockStart;
        state.in_list = true;
      }
      state.wrote_continuation = list || state.in_list;
      return index + 1;
    }
    if list
      && !state.ignore_active
      && !is_break(line)
      && let Some(item) = list_item(line)
    {
      self.writer.line(self.format_list_item(index, end, &item, false));
      state.list_marker = Some(item.marker);
      return index + 1;
    }
    self.writer.line(line);
    index + 1
  }

  /// Writes a line of a paragraph whose lines are shown as they're written.
  fn verbatim_line(&mut self, index: usize, list: bool, state: &mut ContainerState<'a>) -> usize {
    let line = self.lines[index];
    // within a list, a delimited block ends the paragraph
    if line == "+" || list && delimiter(line).is_some() {
      state.mode = Mode::BlockStart;
      return index;
    }
    // it isn't known whether Asciidoctor reads this as an item that ends the paragraph, so the
    // lines after it are kept as they are while still looking for delimited blocks
    if list && is_any_list_item(line) {
      state.mode = Mode::Text { list: false };
    }
    self.writer.line(line);
    index + 1
  }

  /// Formats the line of a list item, unless that would change whether it and the line after it
  /// are read as a section title (ex. `*  item` followed by `^^^^^`).
  fn format_list_item(&self, index: usize, end: usize, item: &ListItem, ignore: bool) -> Cow<'a, str> {
    let line = self.lines[index];
    let formatted = item.format();
    let is_title_with = |text: &str| {
      (index + 1..end)
        .take_while(|&line_index| line_index == index + 1 || is_block_directive(self.lines[line_index - 1]))
        .any(|line_index| setext_section_level(text, self.lines[line_index]).is_some())
    };
    if ignore || is_title_with(line) || is_title_with(&formatted) {
      Cow::Borrowed(line)
    } else {
      Cow::Owned(formatted)
    }
  }

  /// Gets the line that underlines the line at the index as a section title, and the title's
  /// level. Like Asciidoctor, conditional directives between them are skipped.
  fn setext_underline(&self, index: usize, end: usize) -> Option<(usize, usize)> {
    let underline = (index + 1..end).find(|&line_index| !is_block_directive(self.lines[line_index]))?;
    setext_section_level(self.lines[index], self.lines[underline]).map(|level| (underline, level))
  }

  /// Formats a delimited block, returning the index of the line after it.
  fn delimited_block(
    &mut self,
    index: usize,
    end: usize,
    delimiter: Delimiter,
    attributes: &[&str],
    ignore: bool,
  ) -> usize {
    // like Asciidoctor, the block ends at the first line that matches, even one in a nested block
    let close = (index + 1..end).find(|&line_index| self.lines[line_index] == delimiter.terminator);
    let content = index + 1..close.unwrap_or(end);
    self.writer.line(self.lines[index]);
    // an unterminated block is left as it is, since a list item can end it before the end of the
    // document
    if !ignore && close.is_some() && delimiter.kind.is_compound() && Styles::new(attributes).allow_formatting {
      let saved = self.writer.start_container();
      self.format_container(content, false);
      self.writer.end_container(saved);
    } else if let Some(code) = close
      .filter(|_| !ignore)
      .and_then(|_| self.format_code(&delimiter, attributes, content.clone()))
    {
      for line in code {
        self.writer.line(line);
      }
    } else {
      let mut content_end = content.end;
      if close.is_none() {
        // the blank lines at the end of the file
        while content_end > content.start && self.lines[content_end - 1].is_empty() {
          content_end -= 1;
        }
      }
      for line_index in content.start..content_end {
        self.writer.line(self.lines[line_index]);
      }
    }
    match close {
      Some(close) => {
        self.writer.line(self.lines[close]);
        close + 1
      }
      None => end,
    }
  }

  /// Formats the text of a source code block with the plugin for its language, returning its
  /// formatted lines.
  fn format_code(&mut self, delimiter: &Delimiter, attributes: &[&str], content: Range<usize>) -> Option<Vec<String>> {
    let attribute_language = source_language(attributes)?;
    let language = match delimiter.kind {
      BlockKind::Fenced => delimiter.fence_language.or(attribute_language)?,
      BlockKind::Listing => attribute_language?,
      _ => return None,
    };
    let lines = &self.lines[content];
    // callouts would be moved with the code they're on, and the text of directives isn't code
    if lines.iter().all(|line| line.is_empty())
      || lines
        .iter()
        .any(|line| starts_with_directive(line) || ends_with_callout(line))
    {
      return None;
    }
    let mut code = lines.join("\n");
    code.push('\n');
    let formatted = (self.format_code_block)(&language.to_ascii_lowercase(), &code)?;
    let formatted = formatted.trim_end_matches(['\r', '\n']);
    if formatted.trim().is_empty() {
      return None;
    }
    let formatted_lines = formatted
      .split('\n')
      .map(|line| trim_line_end(line).to_string())
      .collect::<Vec<_>>();
    // the block would end early or the line would be read as a directive
    if formatted_lines
      .iter()
      .any(|line| line == delimiter.terminator || starts_with_directive(line))
    {
      return None;
    }
    Some(formatted_lines)
  }

  /// Formats an attribute entry along with the lines its value continues onto, returning the index
  /// of the line after it.
  fn attribute_entry(
    &mut self,
    index: usize,
    end: usize,
    entry: AttributeEntry,
    ignore: bool,
    state: &mut ContainerState,
  ) -> usize {
    let line = self.lines[index];
    self.writer.line(if ignore {
      Cow::Borrowed(line)
    } else {
      Cow::Owned(entry.format())
    });
    let mut next = index + 1;
    if let Some(continuation) = entry.continuation() {
      while next < end && !self.lines[next].is_empty() {
        let line = self.lines[next];
        self.writer.line(line);
        next += 1;
        // Asciidoctor removes directives before it reads the value
        if is_block_directive(line) {
          // which lines continue the value depends on the condition, so the next line isn't
          // known to start a block
          state.mode = Mode::Text { list: false };
        } else if !line.trim_start().ends_with(continuation) {
          break;
        }
      }
    }
    next
  }

  /// Writes the rest of the header, the blank lines after it and the line or delimited block after
  /// those as they are, returning the index of the line after them.
  fn unchanged_header_end(&mut self, index: usize, end: usize, state: &mut ContainerState) -> usize {
    state.mode = Mode::Text { list: false };
    state.in_list = true;
    let mut next = index;
    while next < end && !self.lines[next].is_empty() {
      next = self.next_line_or_block(next, end);
    }
    while next < end && self.lines[next].is_empty() {
      next += 1;
    }
    if next < end {
      next = self.next_line_or_block(next, end);
    }
    for line_index in index..next {
      self.writer.line(self.lines[line_index]);
    }
    if let Some(has_definition) = next
      .checked_sub(1)
      .and_then(|last| description_list_item(self.lines[last]))
    {
      state.description_list = Some(has_definition);
    }
    next
  }

  /// Gets the index of the line after the line at the index or, when it opens a delimited block,
  /// after the block.
  fn next_line_or_block(&self, index: usize, end: usize) -> usize {
    match delimiter(self.lines[index]) {
      Some(delimiter) => (index + 1..end)
        .find(|&line_index| self.lines[line_index] == delimiter.terminator)
        .map_or(end, |close| close + 1),
      None => index + 1,
    }
  }

  /// Writes the lines from a `// dprint-ignore-start` comment through its `// dprint-ignore-end`
  /// comment as they are, returning the index of the line after them.
  fn ignored_range(&mut self, index: usize, end: usize) -> usize {
    let mut next = index + 1;
    while next < end {
      let line = self.lines[next];
      next += 1;
      if comment_text(line).is_some_and(|comment| is_dprint_directive(comment, "dprint-ignore-end")) {
        break;
      }
      // a comment within a delimited block doesn't end the range
      if delimiter(line).is_some() {
        next = self.next_line_or_block(next - 1, end);
      }
    }
    for line_index in index..next {
      self.writer.line(self.lines[line_index]);
    }
    next
  }
}

/// Whether a line after blank lines ends a description list whose last term has a definition,
/// rather than being attached to it or continuing it.
fn ends_list(line: &str) -> bool {
  !is_any_list_item(line)
    && !line.starts_with([' ', '\t'])
    && line != "+"
    && delimiter(line).is_none()
    && !comes_before_block(line)
}

/// Whether the line comes before a block, rather than being part of one (ex. a block attribute
/// line or a comment).
fn comes_before_block(line: &str) -> bool {
  is_block_attribute_line(line)
    || is_block_title(line)
    || comment_text(line).is_some()
    || is_block_directive(line)
    || attribute_entry(line).is_some()
}

/// What the styles of a block's attribute lines (ex. `source` for `[source,rust]`) allow.
struct Styles {
  /// Whether the block is read like one without a style, as opposed to being shown as it is
  /// written (ex. `[verse]` or `[source]`).
  allow_formatting: bool,
  /// Whether a paragraph with the style is verbatim and only ends at a blank line.
  is_verbatim_paragraph: bool,
  /// Whether the block is a section title outside of a section (`[discrete]`).
  is_discrete: bool,
}

impl Styles {
  fn new(attributes: &[&str]) -> Styles {
    let mut styles = Styles {
      allow_formatting: true,
      is_verbatim_paragraph: false,
      is_discrete: false,
    };
    // a later attribute line's style replaces an earlier one's
    for line in attributes {
      match attribute_line_style(line) {
        Style::None => {}
        Style::Named(style) => {
          styles.is_discrete = matches!(style, "discrete" | "float");
          styles.is_verbatim_paragraph = matches!(style, "source" | "listing" | "literal" | "verse");
          styles.allow_formatting &= FORMATTABLE_STYLES.contains(&style);
        }
        Style::Unknown => {
          styles.is_discrete = false;
          styles.is_verbatim_paragraph = false;
          styles.allow_formatting = false;
        }
      }
    }
    styles
  }
}

/// The styles of blocks that hold other blocks or that change how a list or section title looks.
/// Any other style (ex. `source`, `verse`, `pass` or one from an extension) leaves the block as it
/// is.
const FORMATTABLE_STYLES: &[&str] = &[
  "normal",
  "example",
  "sidebar",
  "quote",
  "open",
  "abstract",
  "partintro",
  "NOTE",
  "TIP",
  "IMPORTANT",
  "CAUTION",
  "WARNING",
  "discrete",
  "float",
  "appendix",
  "glossary",
  "bibliography",
  "index",
  "preface",
  "colophon",
  "dedication",
  "arabic",
  "decimal",
  "loweralpha",
  "upperalpha",
  "lowerroman",
  "upperroman",
  "lowergreek",
  "square",
  "circle",
  "disc",
  "none",
  "no-bullet",
  "unstyled",
  "inline",
  "checklist",
  "horizontal",
  "qanda",
];

enum Style<'a> {
  None,
  Named(&'a str),
  /// A style that can't be read without knowing more about the attribute list (ex. a quoted one).
  Unknown,
}

/// Gets the style of a block attribute line, which is its first positional attribute without the
/// shorthand for an id, roles and options (ex. `source` for `[source#id.role%option,rust]`).
fn attribute_line_style(line: &str) -> Style<'_> {
  let Some(inner) = attribute_list(line) else {
    return Style::None;
  };
  let first = inner.split(',').next().unwrap_or("").trim();
  if first.contains(['"', '\'', '{']) {
    return Style::Unknown;
  }
  if first.contains('=') {
    return Style::None;
  }
  let style = first[..first.find(['#', '.', '%']).unwrap_or(first.len())].trim();
  if style.is_empty() {
    Style::None
  } else {
    Style::Named(style)
  }
}

/// Gets the language of a source block from its attribute lines (ex. `rust` for `[source,rust]`
/// or `[,rust]`), returning `Some(None)` when they don't name one and `None` when the block
/// shouldn't be formatted, like when it has substitutions that would see a different text.
fn source_language<'a>(attributes: &[&'a str]) -> Option<Option<&'a str>> {
  let mut language = None;
  for line in attributes {
    let Some(inner) = attribute_list(line) else {
      continue;
    };
    if inner.contains(['"', '\'']) {
      return None;
    }
    let entries = inner.split(',').map(str::trim).collect::<Vec<_>>();
    if entries.iter().any(|entry| {
      let name = entry.split('=').next().unwrap_or("").trim();
      matches!(name, "subs" | "indent")
    }) {
      return None;
    }
    let style = entries[0];
    let style = &style[..style.find(['#', '.', '%']).unwrap_or(style.len())];
    if !style.is_empty() && style != "source" {
      return None;
    }
    if let Some(entry) = entries.get(1).filter(|entry| !entry.is_empty() && !entry.contains('=')) {
      language = Some(*entry);
    }
  }
  Some(language)
}

/// The text within the brackets of a block attribute line, but not of an anchor.
fn attribute_list(line: &str) -> Option<&str> {
  if !is_attribute_list_line(line) {
    return None;
  }
  Some(&line[1..line.len() - 1])
}

/// Collects the formatted lines, removing the blank lines at the start and end of each container
/// and collapsing runs of them.
#[derive(Default)]
struct Writer<'a> {
  lines: Vec<Cow<'a, str>>,
  container_start: usize,
  blank_pending: bool,
}

impl<'a> Writer<'a> {
  fn blank(&mut self) {
    if self.lines.len() > self.container_start {
      self.blank_pending = true;
    }
  }

  fn line(&mut self, text: impl Into<Cow<'a, str>>) {
    if std::mem::take(&mut self.blank_pending) {
      self.lines.push(Cow::Borrowed(""));
    }
    self.lines.push(text.into());
  }

  /// Starts writing the lines of a container, returning the start of the one it's within.
  fn start_container(&mut self) -> usize {
    self.blank_pending = false;
    std::mem::replace(&mut self.container_start, self.lines.len())
  }

  fn end_container(&mut self, outer_start: usize) {
    self.blank_pending = false;
    self.container_start = outer_start;
  }
}
