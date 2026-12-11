// @ts-check
const assert = require("assert");
const createFromBuffer = require("@dprint/formatter").createFromBuffer;
const getBuffer = require("./index").getBuffer;

const formatter = createFromBuffer(getBuffer());

assert.strictEqual(
  formatter.formatText({
    filePath: "file.adoc",
    fileText: "=   Title\n:toc:   left\n\n\n==   Section   \n\n*   one\n**   two\n",
  }),
  "= Title\n:toc: left\n\n== Section\n\n* one\n** two\n",
);

// the contents of verbatim blocks are kept as they are
assert.strictEqual(
  formatter.formatText({
    filePath: "file.adoc",
    fileText: "----\n*   code\n\n\nmore\n----\n",
  }),
  "----\n*   code\n\n\nmore\n----\n",
);

assert.deepStrictEqual(formatter.getFileMatchingInfo(), {
  fileExtensions: ["adoc", "asciidoc"],
  fileNames: [],
  additive: false,
});
