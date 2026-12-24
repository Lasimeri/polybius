// Lane t18 run 25: the highlighter of the terminal library in a probe that bun runs. Imported by a
// probe after ./home_guard.ts.
//
// The library draws an agent's Markdown only when its tree-sitter worker has answered. Its client
// starts the worker with `worker_threads`; the worker listens on `parentPort` only where there is
// no `self.postMessage` (Node, on which the original runs). bun has one, so the worker never hears
// a message there, the client gives up after ten seconds, and a view drawn once shows no text.
// Here the client starts the same worker file as a web worker, whose messages it does hear.
// Nothing else of the library is touched. lanes/t18/markdown_worker_probe.ts shows both ways.
import { TUI } from "./react_probe.ts";
type Any = any;
const core = await import(`${TUI}/../../../../node_modules/@mbears/opentui-core/index.js`);
export const TreeSitterClient: Any = core.TreeSitterClient;

let open = 0;
/** What was asked of the highlighter and what it answered, in order of the answers. */
export const answers: Any[] = [];
const highlightOnce = TreeSitterClient.prototype.highlightOnce;
TreeSitterClient.prototype.highlightOnce = async function (content: string, filetype: string) {
  open += 1;
  try {
    const answer = await highlightOnce.call(this, content, filetype);
    answers.push({ content, filetype, error: answer.error, warning: answer.warning, highlights: answer.highlights?.length });
    return answer;
  } finally {
    open -= 1;
  }
};

/** From now on a client's worker is a web worker. */
export function useWebWorker(): void {
  TreeSitterClient.prototype.startWorker = function () {
    if (this.worker) return;
    const worker = new Worker(this.resolveWorkerPath());
    worker.onmessage = (event: Any) => this.handleWorkerMessage({ data: event.data });
    worker.onerror = (event: Any) => { throw new Error(`the highlighter's worker: ${event.message}`); };
    this.worker = worker;
  };
}

/** How many questions wait for an answer. */
export const waiting = () => open;
