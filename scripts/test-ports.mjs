// freePort(): a port that no other page test takes, also in the seconds before its server opens it.
// Each test used to ask the system for a free port and close it again. Two tests could then get the same one: the second
// server stopped, its page spoke to the server of the other test, and both were red without a clear reason.
import { readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";

const taken = [];
process.on("exit", () => taken.forEach((file) => rmSync(file, { force: true })));

const runs = (pid) => { try { process.kill(pid, 0); return true; } catch (error) { return error.code === "EPERM"; } };
const opens = (port) => new Promise((done) => { const probe = createServer().once("error", () => done(false)).listen(port, "127.0.0.1", () => probe.close(() => done(true))); });
// The file holds the number of the test that has the port. A test that was killed leaves its file behind: it does not count.
const reserve = (file) => {
  try { writeFileSync(file, String(process.pid), { flag: "wx" }); return true; } catch { /* somebody has it */ }
  try { if (!runs(Number(readFileSync(file, "utf8")))) rmSync(file, { force: true }); } catch { /* just given back */ }
  return false;
};

export async function freePort() {
  for (;;) {
    const port = 20000 + Math.floor(Math.random() * 12000); // below the ports that the system hands out by itself
    const file = join(tmpdir(), `helvyx-test-port-${port}`);
    if (!reserve(file)) continue;
    taken.push(file);
    if (await opens(port)) return port;
  }
}
