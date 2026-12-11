# @dprint/asciidoc

npm distribution of [dprint-plugin-asciidoc](https://github.com/dprint/dprint-plugin-asciidoc), which formats AsciiDoc files.

Use this with [@dprint/formatter](https://github.com/dprint/js-formatter) or just use @dprint/formatter and download the [dprint-plugin-asciidoc Wasm file](https://github.com/dprint/dprint-plugin-asciidoc/releases).

## Example

```ts
import { getBuffer } from "@dprint/asciidoc";
import { createFromBuffer } from "@dprint/formatter";

const formatter = createFromBuffer(getBuffer());

console.log(
  formatter.formatText({
    filePath: "file.adoc",
    fileText: "=   Title\n\n\n*   item\n",
  }),
);
```
