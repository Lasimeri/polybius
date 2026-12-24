// Lane t18 run 39: asks the terminal library's highlighter directly, without a screen, and reads a
// text with the same grammar and the same queries beside it. Import home_guard.ts first.
//   ask       what the worker answers to a text of a file type: [start, end, group, meta]
//   treeOf    the syntax tree of the text, as the grammar library writes it
//   queryOf   the highlight query of a file type: its captures in order, and which of them a text gives
import { TreeSitterClient, useWebWorker } from "./highlighter.ts";
import { readFileSync } from "node:fs";
import { TUI } from "./react_probe.ts";
type Any = any;
const modules = `${TUI}/../../../../node_modules`;
const { getTreeSitterClient } = (await import(`${modules}/@mbears/opentui-core/index.js`)) as Any;
const { Parser, Language, Query } = (await import(`${modules}/web-tree-sitter/tree-sitter.js`)) as Any;
useWebWorker();
const client = getTreeSitterClient();
if (!(client instanceof TreeSitterClient)) throw new Error("another client than the one with the web worker");
await client.initialize();

export const ask = async (text: string, filetype: string): Promise<Any[]> => {
  const answer = await client.highlightOnce(text, filetype);
  if (answer.error || answer.warning) throw new Error(`${filetype}: ${answer.error ?? answer.warning}`);
  return answer.highlights ?? [];
};

await Parser.init();
const assets = `${modules}/@mbears/opentui-core/assets`;
const languages = new Map<string, Any>();
const languageOf = async (filetype: string): Promise<Any> => {
  if (!languages.has(filetype)) {
    const language = await Language.load(`${assets}/${filetype}/tree-sitter-${filetype}.wasm`);
    const parser = new Parser();
    parser.setLanguage(language);
    languages.set(filetype, { language, parser });
  }
  return languages.get(filetype);
};
export const treeOf = async (text: string, filetype: string): Promise<string> =>
  (await languageOf(filetype)).parser.parse(text).rootNode.toString();

export const queryOf = async (filetype: string) => {
  const { language, parser } = await languageOf(filetype);
  const source = readFileSync(`${assets}/${filetype}/highlights.scm`, "utf8");
  const query = new Query(language, source);
  /** Each pattern of the query: its number, its line in the file, its text in one line. */
  const patterns = Array.from({ length: query.patternCount() }, (_, at) => {
    const from = query.startIndexForPattern(at);
    const text = source.slice(from, query.endIndexForPattern(at)).replace(/("(?:[^"\\]|\\.)*")|;[^\n]*/g, "$1").replace(/\s+/g, " ").trim();
    return { at, line: source.slice(0, from).split("\n").length, text };
  });
  /** What the query gives on a text: [start, end, group, pattern]. */
  const captures = (text: string): Any[] =>
    query.captures(parser.parse(text).rootNode).map((one: Any) => [one.node.startIndex, one.node.endIndex, one.name, one.patternIndex]);
  /** What the query gives on a text: [group, type of the node, pattern]. */
  const nodeCaptures = (text: string): Any[] =>
    query.captures(parser.parse(text).rootNode).map((one: Any) => [one.name, one.node.type, one.patternIndex]);
  return { patterns, captures, nodeCaptures };
};
