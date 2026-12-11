# dprint-plugin-asciidoc

[![](https://img.shields.io/crates/v/dprint-plugin-asciidoc.svg)](https://crates.io/crates/dprint-plugin-asciidoc) [![npm version](https://img.shields.io/npm/v/@dprint/asciidoc.svg)](https://www.npmjs.com/package/@dprint/asciidoc) [![CI](https://github.com/dprint/dprint-plugin-asciidoc/workflows/CI/badge.svg)](https://github.com/dprint/dprint-plugin-asciidoc/actions?query=workflow%3ACI)

AsciiDoc formatting plugin for [dprint](https://github.com/dprint/dprint).

It formats files with the `.adoc` and `.asciidoc` extensions. `.asc` is left out, since it's more often an ASCII armored PGP file.

## Install

[Install](https://dprint.dev/install/) and [setup](https://dprint.dev/setup/) dprint.

Then in your project's directory with a dprint.json file, run:

```shellsession
dprint add asciidoc
```

## Configuration

To add configuration, specify an `"asciidoc"` key in your dprint.json:

```jsonc
{
  "asciidoc": {
    "newLineKind": "crlf",
  },
  "plugins": [
    // ...etc...
  ],
}
```

| Option        | Default | Description                                  |
| ------------- | ------- | -------------------------------------------- |
| `newLineKind` | `lf`    | The kind of newline: `auto`, `crlf` or `lf`. |

## What it formats

AsciiDoc gives meaning to almost every line, so the plugin reads a document the way [Asciidoctor](https://asciidoctor.org) does and only changes what Asciidoctor reads the same either way. It:

- Removes the whitespace at the end of lines, which Asciidoctor removes when it reads them.
- Collapses runs of blank lines into one, and removes the blank lines at the start and end of the document and of the blocks that hold other blocks (ex. an example block).
- Writes a single space after the marker of a section title (ex. `==   Title` becomes `== Title`) and of a list item (ex. `*   item` becomes `* item`), keeping the item's indentation.
- Writes a single space between the name and value of an attribute entry (ex. `:toc:   left` becomes `:toc: left`).
- Formats the code in source blocks (ex. `[source,rust]` followed by a `----` block, or a `` ```rust `` block) with the dprint plugin for the language, when there's one in your configuration.

It keeps:

- The text of paragraphs and list items after their first line.
- The contents of listing, literal, passthrough, comment and table blocks, and of blocks with a verbatim style (ex. `[verse]` or `[source]`).
- A source block with callouts (ex. `// <1>`), preprocessor directives, or `subs` or `indent` attributes, since formatting would change what they refer to or how they're shown.
- The blank lines where how many there are changes what Asciidoctor reads, like after a `+` list continuation or within a description list.
- The block around a conditional preprocessor directive (ex. `ifdef::env-github[]`), since what's in it depends on the condition.

A `// dprint-ignore` comment leaves the block below it as it is, and the lines between `// dprint-ignore-start` and `// dprint-ignore-end` comments are left as they are. A file whose first comments include a `// dprint-ignore-file` comment is left as it is.

## JS Formatting API

- [JS Formatter](https://github.com/dprint/js-formatter) - Browser/Deno and Node
- [npm package](https://www.npmjs.com/package/@dprint/asciidoc)

## Development

`scripts/asciidoctor_check.ts` formats AsciiDoc files, or random documents made of the lines AsciiDoc gives meaning to, and checks that Asciidoctor renders the output the same as the input. See the top of the script for how to run it.

## License

This project is licensed under the MIT License - see the [LICENSE](LICENSE) file for details.
