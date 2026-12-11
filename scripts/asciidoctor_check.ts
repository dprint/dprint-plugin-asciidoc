// Checks that formatting doesn't change what Asciidoctor renders, and that formatting the output
// again doesn't change it.
//
// Build the plugin first:
//   cargo build --release --target wasm32-unknown-unknown --features wasm
//
// Then check real files, listed one per line in a file:
//   deno run -A scripts/asciidoctor_check.ts files <file-list.txt>
//
// Or random documents made of the lines AsciiDoc gives meaning to, which writes each failing
// document, with the lines that don't matter to the failure removed, to `fail-<seed>-<n>.adoc`:
//   deno run -A scripts/asciidoctor_check.ts fuzz <count> <seed>
import { createFromBuffer } from "npm:@dprint/formatter@0.4.1";
import Asciidoctor from "npm:asciidoctor@3.0.4";

const wasmPath = new URL("../target/wasm32-unknown-unknown/release/dprint_plugin_asciidoc.wasm", import.meta.url);
const asciidoctor = Asciidoctor();
// warnings include line numbers, which move when blank lines are removed
asciidoctor.LoggerManager.setLogger(asciidoctor.NullLogger.create());
const formatter = createFromBuffer(Deno.readFileSync(wasmPath));
formatter.setConfig({}, {});

const [command, ...args] = Deno.args;
if (command === "files") {
  checkFiles(Deno.readTextFileSync(args[0]).split("\n").filter((line) => line.length > 0));
} else if (command === "fuzz") {
  fuzz(Number(args[0] ?? 10_000), Number(args[1] ?? 1));
} else {
  console.error("Usage: asciidoctor_check.ts files <file-list.txt> | fuzz <count> <seed>");
  Deno.exit(1);
}

function checkFiles(files: string[]) {
  let changed = 0;
  let failures = 0;
  for (const file of files) {
    const input = Deno.readTextFileSync(file);
    const output = format(input);
    if (output === input) continue;
    changed++;
    const problem = getProblem(input, output);
    if (problem) {
      failures++;
      console.log(`${problem}: ${file}`);
    }
  }
  console.log(`files: ${files.length}, changed: ${changed}, failures: ${failures}`);
  if (failures > 0) Deno.exit(1);
}

function fuzz(count: number, seed: number) {
  const random = createRandom(seed);
  const pick = <T>(items: T[]) => items[Math.floor(random() * items.length)];
  const spaces = () => pick(["", " ", "  ", "\t", "   "]);
  const text = () => pick(["text", "Some words here", "x", "Code", "Ab", "a *b* c", "NOTE: note", "term"]);
  const lineMakers: (() => string)[] = [
    () => "",
    () => "",
    () => "",
    () => text() + spaces(),
    () => spaces() + text(),
    () =>
      spaces() + pick(["*", "**", "***", "-", ".", "..", "1.", "b.", "iv)", "•", "******"])
      + pick([" ", "  ", "\t"]) + text(),
    () => pick(["*", "-", "**"]) + spaces(),
    () => pick(["=", "==", "===", "#", "##", "=======", "=="]) + pick(["", " ", "   "]) + text() + spaces(),
    () => pick(["----", "....", "====", "****", "____", "++++", "////", "--", "|===", "```", "```rust", "-----"]),
    () => pick(["-----", "~~~~", "^^^^", "++++", "====", "--", "---", "===", "++"]),
    () =>
      pick([
        "[source,rust]",
        "[verse]",
        "[NOTE]",
        "[discrete]",
        "[quote, Someone]",
        "[#id]",
        "[[anchor]]",
        "[source]",
        "[literal]",
        "[comment]",
        "[]",
        "[horizontal]",
        "[pass]",
      ]),
    () => pick([".Title", ". item", "...", ".5"]),
    () => pick([":name:", ":name:" + pick([" ", "   "]) + "value", ":long: a \\", ":a: b +", ":!x:"]),
    () => pick(["+", "+", " +"]),
    () => pick(["// comment", "// dprint-ignore", "// dprint-ignore-start", "// dprint-ignore-end", "///"]),
    () => pick(["ifdef::x[]", "endif::[]", "ifndef::x[]", "ifdef::x[text]"]),
    () => pick(["term::" + spaces() + text(), "term:::", "q;; a", "<1>" + pick([" ", "  "]) + text(), "<.> x"]),
    () => pick(["'''", "<<<", "* * *", "- - -", "***", "---", "  ***", "*  *  *"]),
    () => pick(["image::a.png[]", "toc::[]", "|a |b", "| c"]),
  ];

  let changed = 0;
  let failures = 0;
  for (let i = 0; i < count; i++) {
    const lines = random() < 0.3 ? ["= Doc Title" + spaces()] : [];
    const lineCount = 1 + Math.floor(random() * 14);
    for (let j = 0; j < lineCount; j++) lines.push(pick(lineMakers)());
    const input = lines.join("\n") + "\n";
    const output = format(input);
    if (output === input) continue;
    changed++;
    const problem = getProblem(input, output);
    if (problem) {
      failures++;
      const minimized = minimize(lines);
      Deno.writeTextFileSync(`fail-${seed}-${failures}.adoc`, minimized.join("\n") + "\n");
      console.log(`${problem}: ${JSON.stringify(minimized)}`);
    }
  }
  console.log(`documents: ${count}, changed: ${changed}, failures: ${failures}`);
  if (failures > 0) Deno.exit(1);
}

function format(text: string) {
  return formatter.formatText({ filePath: "file.adoc", fileText: text });
}

function getProblem(input: string, output: string) {
  if (format(output) !== output) return "unstable";
  if (convert(input) !== convert(output)) return "rendered differently";
  return undefined;
}

function convert(text: string) {
  return asciidoctor.convert(text, {
    safe: "secure",
    standalone: true,
    attributes: { reproducible: "", nofooter: "", linkcss: "", x: "" },
  }) as string;
}

/** Removes the lines that the failure doesn't depend on. */
function minimize(lines: string[]) {
  const fails = (lines: string[]) => {
    const input = lines.join("\n") + "\n";
    const output = format(input);
    return output !== input && getProblem(input, output) !== undefined;
  };
  for (let i = 0; i < lines.length; i++) {
    const candidate = lines.toSpliced(i, 1);
    if (fails(candidate)) {
      lines = candidate;
      i = -1;
    }
  }
  return lines;
}

function createRandom(seed: number) {
  // mulberry32
  return () => {
    seed = (seed + 0x6d2b79f5) | 0;
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}
