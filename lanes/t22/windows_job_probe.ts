// What attachProcessToWindowsJobObject answers off Windows and with a fake API on win32.
// Run: ./x js lanes/t22/windows_job_probe.ts
import { attachProcessToWindowsJobObject } from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/adapters/src/mcp/windows-job-object.ts";

const calls: string[] = [];
const api = (assignOk: boolean, createOk = true, throwAssign = false) => ({
  create: () => { calls.push("create"); return createOk ? {} : undefined; },
  assign: (_j: object, pid: number) => { calls.push(`assign ${pid}`); if (throwAssign) throw new Error("x"); return assignOk; },
  terminate: () => { calls.push("terminate"); },
  close: () => { calls.push("close"); },
});
const show = (name: string, v: unknown) => { console.log(`job\t${name}\t${JSON.stringify(v === undefined ? "undefined" : typeof v)}\t${JSON.stringify(calls.splice(0))}`); };
show("linux", await attachProcessToWindowsJobObject(100, { platform: "linux", api: api(true) }));
show("default platform", await attachProcessToWindowsJobObject(100, { api: api(true) }));
show("win32 bad pid", await attachProcessToWindowsJobObject(0, { platform: "win32", api: api(true) }));
show("win32 assign fails", await attachProcessToWindowsJobObject(7, { platform: "win32", api: api(false) }));
show("win32 create fails", await attachProcessToWindowsJobObject(7, { platform: "win32", api: api(true, false) }));
show("win32 assign throws", await attachProcessToWindowsJobObject(7, { platform: "win32", api: api(true, true, true) }));
const c = await attachProcessToWindowsJobObject(7, { platform: "win32", api: api(true) });
c?.terminate(); c?.close(); c?.close(); c?.terminate();
show("win32 ok then terminate close close terminate", c);
