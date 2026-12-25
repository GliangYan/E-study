// Isolated test services only. This creates practice records for the test account.
import { randomUUID as id } from "node:crypto";
import assert from "node:assert/strict";
const root = "http://127.0.0.1:8100/api/v1/compiler/sessions";
const token = process.env.COMPILER_TEST_TOKEN;
assert(
  token && process.env.APP_ENV === "test",
  "Use a temporary test account and APP_ENV=test",
);
const headers = {
  Authorization: "Bearer " + token,
  "Content-Type": "application/json",
};
async function call(url, body) {
  const response = await fetch(root + url, {
    headers,
    method: body ? "POST" : "GET",
    body: JSON.stringify(body),
  });
  if (!response.ok) throw Error(String(response.status));
  return (await response.json()).data;
}
const settings = {
  mode: "compile",
  source: "random",
  level: "cet4",
  difficulty: "normal",
};
let b = await call("", { request_id: id(), settings });
const path = "/" + b.session;
assert.equal(b.workflow.status, "awaiting_answer");
assert(!b.tasks[0].solution && !b.tasks[0].word);
const cmd = (action, more = {}) => ({
  action,
  interrupt_id: b.workflow.interrupt_id,
  request_id: id(),
  ...more,
});
const resume = async (action, more = {}) => {
  b = await call("/" + b.session + "/resume", cmd(action, more));
  console.log(
    action,
    b.workflow.status,
    b.workflow.wait?.index,
    b.workflow.wait?.outcome,
  );
};
let wrong = cmd("submit", { answer: b.tasks[0].sentence });
b = await call(path + "/resume", wrong);
assert(b.records[0].result.status === "failed");
const attempt_id = b.records[0].attempt_id;
assert.equal((await call(path + "/resume", wrong)).tasks[0].attempts, 1);
await assert.rejects(
  call(path + "/resume", { ...wrong, request_id: id() }),
  /409/,
);
const outcomes = await Promise.allSettled([
  call(path + "/resume", cmd("hint")),
  call(path + "/resume", cmd("hint")),
]);
console.log(
  "parallel",
  outcomes.map((o) => o.status),
);
assert.equal(outcomes.filter((o) => o.status === "fulfilled").length, 1);
b = await call(path);
assert.equal(b.tasks[0].hints.length, 1);
await resume("reveal");
const solution = b.tasks[0].solution;
if (b.workflow.wait.allowed.includes("next")) await resume("next");
await resume("finish");
const orig = await call(path);
b = await call(path + "/branches", { request_id: id(), attempt_id });
assert.equal(b.tasks.length, 1);
assert(
  !b.tasks[0].solution && !b.tasks[0].hints.length && !b.tasks[0].attempts,
);

await resume("submit", { answer: solution });
assert.equal(b.workflow.calls, 0);
assert.equal(b.records[0].result.status, "passed");
assert.deepEqual((await call(path)).records, orig.records);
assert.equal(b.workflow.parent, orig.session);
const stream = await fetch(root + "/" + b.session + "/events", { headers });
assert.match(stream.headers.get("content-type"), /text\/event-stream/);
const frame = JSON.parse((await stream.text()).replace(/^data: ?/, ""));
assert.deepEqual(Object.keys(frame).sort(), ["events", "status"]);
assert(frame.events.includes("validation_local"));
console.log("PASS");
