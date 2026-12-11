use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use dprint_core::configuration::*;
use dprint_development::*;
use dprint_plugin_asciidoc::configuration::ConfigurationBuilder;
use dprint_plugin_asciidoc::configuration::resolve_config;
use dprint_plugin_asciidoc::*;
use serde_json::Value;

#[test]
fn test_specs() {
  let global_config = GlobalConfiguration::default();

  run_specs(
    &PathBuf::from("./tests/specs"),
    &ParseSpecOptions {
      default_file_name: "file.adoc",
    },
    &RunSpecsOptions {
      fix_failures: false,
      format_twice: true,
    },
    Arc::new(move |_file_path, file_text, _range, spec_config| {
      let spec_config: ConfigKeyMap = serde_json::from_value(spec_config.clone().into()).unwrap();
      let config_result = resolve_config(spec_config, &global_config);
      ensure_no_diagnostics(&config_result.diagnostics);
      Ok(format_text(file_text, &config_result.config, format_code_block))
    }),
    Arc::new(move |_file_path, _file_text, _spec_config| panic!("Plugin does not support dprint-core tracing.")),
  )
}

/// Formats `shout` code blocks by upper casing them and `nospace` ones by removing their spaces.
/// Code blocks in other languages are left as they are, like ones no plugin formats.
fn format_code_block(language: &str, code: &str) -> Option<String> {
  match language {
    "shout" => Some(code.to_uppercase()),
    "nospace" => Some(code.replace(' ', "")),
    _ => None,
  }
}

#[test]
fn should_format_empty_file() {
  let config = ConfigurationBuilder::new().build();
  assert_eq!(format_text("", &config, no_code_blocks), None);
  assert_eq!(format_text("\n\n  \n", &config, no_code_blocks).as_deref(), Some(""));
}

#[test]
fn should_add_final_newline() {
  let config = ConfigurationBuilder::new().build();
  assert_eq!(format_text("Text", &config, no_code_blocks).as_deref(), Some("Text\n"));
}

#[test]
fn should_strip_bom() {
  let config = ConfigurationBuilder::new().build();
  assert_eq!(
    format_text("\u{FEFF}= Title\n", &config, no_code_blocks).as_deref(),
    Some("= Title\n")
  );
}

#[test]
fn should_handle_windows_newlines() {
  let config = ConfigurationBuilder::new().build();
  let result = format_text("= Title\r\n\r\n\r\n*  item\r\n", &config, no_code_blocks);
  assert_eq!(result.as_deref(), Some("= Title\n\n* item\n"));
}

#[test]
fn should_keep_windows_newlines_in_auto_mode() {
  let config = ConfigurationBuilder::new().new_line_kind(NewLineKind::Auto).build();
  let result = format_text("= Title\r\n\r\n\r\nText\r\n", &config, no_code_blocks);
  assert_eq!(result.as_deref(), Some("= Title\r\n\r\nText\r\n"));
}

#[test]
fn should_write_crlf_newlines() {
  let config = ConfigurationBuilder::new()
    .new_line_kind(NewLineKind::CarriageReturnLineFeed)
    .build();
  let result = format_text("Text\n----\ncode\n\n----\n", &config, no_code_blocks);
  assert_eq!(result.as_deref(), Some("Text\r\n----\r\ncode\r\n\r\n----\r\n"));
}

/// Only the whitespace Asciidoctor removes is removed.
#[test]
fn should_keep_unicode_whitespace() {
  let config = ConfigurationBuilder::new().build();
  assert_eq!(format_text("Text\u{a0}\n", &config, no_code_blocks), None);
  assert_eq!(
    format_text("Text \t\u{b}\u{c}\n", &config, no_code_blocks).as_deref(),
    Some("Text\n")
  );
}

#[test]
fn should_format_source_code_blocks() {
  let config = ConfigurationBuilder::new().build();
  let format = |text: &str| format_text(text, &config, format_code_block);
  assert_eq!(
    format("[source,shout]\n----\nhello\n----\n").as_deref(),
    Some("[source,shout]\n----\nHELLO\n----\n")
  );
  assert_eq!(
    format("[,shout]\n----\nhello\n----\n").as_deref(),
    Some("[,shout]\n----\nHELLO\n----\n")
  );
  assert_eq!(
    format("[source#id.role%linenums,shout,linenums]\n----\nhello\n----\n").as_deref(),
    Some("[source#id.role%linenums,shout,linenums]\n----\nHELLO\n----\n")
  );
  assert_eq!(
    format("```shout\nhello\n```\n").as_deref(),
    Some("```shout\nHELLO\n```\n")
  );
  // the language is passed in lower case
  assert_eq!(
    format("```SHOUT\nhello\n```\n").as_deref(),
    Some("```SHOUT\nHELLO\n```\n")
  );
  // after a paragraph
  assert_eq!(
    format("Text\n```shout\nhello\n```\n").as_deref(),
    Some("Text\n```shout\nHELLO\n```\n")
  );
  // within a compound block
  assert_eq!(
    format("====\n[source,shout]\n----\nhello\n----\n====\n").as_deref(),
    Some("====\n[source,shout]\n----\nHELLO\n----\n====\n")
  );
}

#[test]
fn should_leave_code_blocks_that_cannot_be_formatted_safely() {
  let config = ConfigurationBuilder::new().build();
  for text in [
    // no language or a language without a plugin
    "----\nhello\n----\n",
    "[source]\n----\nhello\n----\n",
    "[source,ruby]\n----\nhello\n----\n",
    // not a source block
    "[listing,shout]\n----\nhello\n----\n",
    "[source,shout]\n....\nhello\n....\n",
    "[source,shout]\n--\nhello\n--\n",
    // substitutions and indentation would change the text
    "[source,shout,subs=attributes+]\n----\nhello\n----\n",
    "[source,shout,indent=0]\n----\nhello\n----\n",
    "[source,shout,\"quoted\"]\n----\nhello\n----\n",
    // callouts
    "[source,shout]\n----\nhello // <1>\n----\n<1> greeting\n",
    "[source,shout]\n----\nhello <.>\n----\n<.> greeting\n",
    // directives
    "[source,shout]\n----\ninclude::hello.txt[]\n----\n",
    "[source,shout]\n----\nifdef::x[]\nhello\nendif::[]\n----\n",
    // unterminated
    "[source,shout]\n----\nhello\n",
    // ignored
    "// dprint-ignore\n[source,shout]\n----\nhello\n----\n",
  ] {
    assert_eq!(format_text(text, &config, format_code_block), None, "{text}");
  }
}

#[test]
fn should_not_let_formatted_code_end_its_block() {
  let config = ConfigurationBuilder::new().build();
  let text = "[source,nospace]\n----\n-   -   -   -\n----\n";
  assert_eq!(format_text(text, &config, format_code_block), None);
}

#[test]
fn should_quickly_format_large_files() {
  let config = ConfigurationBuilder::new().build();
  let texts = [
    "*   item\n".repeat(100_000),
    "Text\n\n".repeat(100_000),
    format!("====\n{}====\n", "----\ncode\n----\n".repeat(50_000)),
    // every line could start a block that's never closed
    "====\n****\n".repeat(50_000),
  ];
  for text in texts {
    let start = std::time::Instant::now();
    format_text(&text, &config, no_code_blocks);
    assert!(start.elapsed().as_secs() < 5, "took {:?}", start.elapsed());
  }
}

#[test]
fn should_use_global_config() {
  let global_config = GlobalConfiguration {
    new_line_kind: Some(NewLineKind::CarriageReturnLineFeed),
    ..Default::default()
  };
  let config = resolve_config(ConfigKeyMap::new(), &global_config).config;
  assert_eq!(
    format_text("Text\n", &config, no_code_blocks).as_deref(),
    Some("Text\r\n")
  );
}

/// The schema's defaults must be what the plugin resolves without any configuration, and every
/// property must be in exactly one of its sections.
#[test]
fn should_have_schema_matching_config() {
  let schema: Value = serde_json::from_str(include_str!("../deployment/schema.json")).unwrap();
  let properties = schema["properties"].as_object().unwrap();

  let resolved =
    serde_json::to_value(resolve_config(ConfigKeyMap::new(), &GlobalConfiguration::default()).config).unwrap();
  let resolved = resolved.as_object().unwrap();
  assert_eq!(
    properties.keys().collect::<BTreeSet<_>>(),
    resolved.keys().collect::<BTreeSet<_>>()
  );
  for (name, property) in properties {
    assert_eq!(property["default"], resolved[name], "default of {name}");
  }

  let mut section_names = Vec::new();
  for section in schema["x-sections"].as_array().unwrap() {
    for name in section["properties"].as_array().unwrap() {
      section_names.push(name.as_str().unwrap());
    }
  }
  assert_eq!(section_names.len(), properties.len());
  assert_eq!(
    section_names.into_iter().collect::<BTreeSet<_>>(),
    properties.keys().map(|name| name.as_str()).collect::<BTreeSet<_>>()
  );
}

fn no_code_blocks(_language: &str, _code: &str) -> Option<String> {
  None
}
