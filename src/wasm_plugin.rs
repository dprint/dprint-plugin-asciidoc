use std::path::PathBuf;

use super::code_block_tags::tag_to_extension;
use super::configuration::Configuration;
use super::configuration::resolve_config;

use dprint_core::configuration::ConfigKeyMap;
use dprint_core::configuration::GlobalConfiguration;
use dprint_core::generate_plugin_code;
use dprint_core::plugins::CheckConfigUpdatesMessage;
use dprint_core::plugins::ConfigChange;
use dprint_core::plugins::FileMatchingInfo;
use dprint_core::plugins::FormatError;
use dprint_core::plugins::FormatRange;
use dprint_core::plugins::FormatResult;
use dprint_core::plugins::PluginInfo;
use dprint_core::plugins::PluginResolveConfigurationResult;
use dprint_core::plugins::SyncFormatRequest;
use dprint_core::plugins::SyncHostFormatRequest;
use dprint_core::plugins::SyncPluginHandler;
use dprint_core::plugins::format_file_bytes_as_text;

/// Extensions of files that are written in AsciiDoc. `.asc` is left out, since it's more often
/// an ASCII armored PGP file.
const FILE_EXTENSIONS: &[&str] = &["adoc", "asciidoc"];

struct AsciiDocPluginHandler;

impl SyncPluginHandler<Configuration> for AsciiDocPluginHandler {
  fn resolve_config(
    &mut self,
    config: ConfigKeyMap,
    global_config: &GlobalConfiguration,
  ) -> PluginResolveConfigurationResult<Configuration> {
    let result = resolve_config(config, global_config);
    PluginResolveConfigurationResult {
      config: result.config,
      diagnostics: result.diagnostics,
      file_matching: FileMatchingInfo {
        file_extensions: FILE_EXTENSIONS.iter().map(|e| e.to_string()).collect(),
        file_names: Vec::new(),
        additive: false,
      },
    }
  }

  fn check_config_updates(&self, _message: CheckConfigUpdatesMessage) -> Result<Vec<ConfigChange>, FormatError> {
    Ok(Vec::new())
  }

  fn plugin_info(&mut self) -> PluginInfo {
    let version = env!("CARGO_PKG_VERSION").to_string();
    PluginInfo {
      name: env!("CARGO_PKG_NAME").to_string(),
      version: version.clone(),
      config_key: "asciidoc".to_string(),
      help_url: "https://dprint.dev/plugins/asciidoc".to_string(),
      config_schema_url: format!(
        "https://plugins.dprint.dev/dprint/dprint-plugin-asciidoc/{}/schema.json",
        version
      ),
      update_url: Some("https://plugins.dprint.dev/dprint/dprint-plugin-asciidoc/latest.json".to_string()),
      supports_range_formatting: false,
      skip_stable_format: false,
    }
  }

  fn license_text(&mut self) -> String {
    std::str::from_utf8(include_bytes!("../LICENSE")).unwrap().into()
  }

  fn format(
    &mut self,
    request: SyncFormatRequest<Configuration>,
    mut format_with_host: impl FnMut(SyncHostFormatRequest) -> FormatResult,
  ) -> FormatResult {
    // a code block the plugin for its language can't format (ex. one with a syntax error) is left
    // as it is
    let format_code_block = |language: &str, code: &str| {
      let file_path = PathBuf::from(format!("file.{}", tag_to_extension(language)?));
      let result = format_with_host(SyncHostFormatRequest {
        file_path: &file_path,
        file_bytes: code.as_bytes(),
        range: FormatRange::None,
        override_config: &ConfigKeyMap::new(),
      });
      match result {
        Ok(Some(bytes)) => String::from_utf8(bytes).ok(),
        _ => None,
      }
    };
    format_file_bytes_as_text(request.file_bytes, request.range, |file_text, _range| {
      Ok(crate::format_text(&file_text, request.config, format_code_block))
    })
  }
}

generate_plugin_code!(AsciiDocPluginHandler, AsciiDocPluginHandler);
