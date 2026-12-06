import assert from "node:assert/strict";
import test from "node:test";
import { mkdtempSync, rmSync, statSync, writeFileSync } from "node:fs";
import { createConnection } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Focus, STALE_MS, parseWanted, socketPath, startFocusSocket, type SlackUser, type Wanted } from "../src/focus.ts";
import { Installations, type Installation } from "../src/installations.ts";

const owner: Installation = { teamId: "T1", ownerUserId: "U1", botToken: "bot", botUserId: "UB", botId: "B", userToken: "user" };
const lotus = ":person_in_lotus_position:";
const T0 = 1_800_000_000; // seconds

/** A pretend Slack account, recording every call. */
function account(start: { text?: string; emoji?: string; expiration?: number; snoozeUntil?: number } = {}) {
  const state = { text: start.text ?? "", emoji: start.emoji ?? "", expiration: start.expiration ?? 0,
    snoozeUntil: start.snoozeUntil ?? 0 };
  const calls: string[] = [];
  let failNext = false;
  const clock = { now: T0 * 1000 };
  const slack: SlackUser = {
    async getProfile(token) { assert.equal(token, "user"); calls.push("get"); return { ...state }; },
    async setProfile(_, p) {
      if (failNext) { failNext = false; throw Object.assign(new Error("boom"), { data: { error: "ratelimited" } }); }
      calls.push(`set ${p.emoji} ${p.text} ${p.expiration}`);
      Object.assign(state, p);
    },
    async dndInfo() { calls.push("dnd"); return { enabled: state.snoozeUntil > clock.now / 1000, endtime: state.snoozeUntil }; },
    async snooze(_, minutes) {
      calls.push(`snooze ${minutes}`);
      state.snoozeUntil = Math.floor(clock.now / 1000) + minutes * 60;
      return state.snoozeUntil;
    },
    async endSnooze() { calls.push("end snooze"); state.snoozeUntil = 0; },
  };
  return { state, calls, slack, clock, fail: () => { failNext = true; } };
}

const status = (until: number, text = "Focusing with Zenosyne"): Wanted =>
  ({ status: { text, emoji: lotus, until }, pause_until: null });

test("requests are validated, and long text is shortened to Slack's limit", () => {
  assert.deepEqual(parseWanted('{"status":null,"pause_until":null}'), { status: null, pause_until: null });
  const long = parseWanted(JSON.stringify(status(T0, "🧘".repeat(150))));
  assert.equal(Array.from(long.status!.text).length, 100);
  for (const bad of ["null", "[]", '{"status":{"text":"x","emoji":"rocket","until":1}}',
    '{"status":{"text":"x","emoji":":rocket:","until":-1}}', '{"pause_until":"soon"}']) {
    assert.throws(() => parseWanted(bad), bad);
  }
});

test("the status is set once, renewed when its end changes, and the earlier one restored", async () => {
  const a = account({ text: "On a train", emoji: ":train:", expiration: 0 });
  const focus = new Focus(() => [owner], a.slack, () => a.clock.now);
  await focus.report(status(T0 + 3600));
  await focus.report(status(T0 + 3600));
  await focus.sync();
  assert.deepEqual(a.calls, ["get", `set ${lotus} Focusing with Zenosyne ${T0 + 3600}`]);
  await focus.report(status(T0 + 4200));
  assert.equal(a.calls.at(-1), `set ${lotus} Focusing with Zenosyne ${T0 + 4200}`);
  await focus.report({ status: null, pause_until: null });
  assert.deepEqual([a.state.text, a.state.emoji], ["On a train", ":train:"]);
});

test("a status changed by hand is left alone, and an expired earlier one is not restored", async () => {
  const a = account({ text: "Lunch", emoji: ":taco:", expiration: T0 + 30 });
  const focus = new Focus(() => [owner], a.slack, () => a.clock.now);
  await focus.report(status(T0 + 3600));
  a.clock.now += 120_000;
  await focus.report({ status: null, pause_until: null });
  assert.deepEqual([a.state.text, a.state.emoji, a.state.expiration], ["", "", 0], "cleared, not restored");

  await focus.report(status(T0 + 3600));
  Object.assign(a.state, { text: "In a meeting", emoji: ":calendar:" });
  await focus.report({ status: null, pause_until: null });
  assert.equal(a.state.text, "In a meeting");
});

test("Zenosyne going quiet undoes everything", async () => {
  const a = account();
  const focus = new Focus(() => [owner], a.slack, () => a.clock.now);
  await focus.report({ ...status(T0 + 3600), pause_until: T0 + 3600 });
  assert.equal(a.state.text, "Focusing with Zenosyne");
  assert.equal(a.state.snoozeUntil, T0 + 3600);
  a.clock.now += STALE_MS - 1;
  await focus.sync();
  assert.equal(a.state.text, "Focusing with Zenosyne");
  a.clock.now += 2;
  await focus.sync();
  assert.equal(a.state.text, "");
  assert.equal(a.state.snoozeUntil, 0);
});

test("notifications are paused until the end, and a longer snooze already on is kept", async () => {
  const a = account();
  const focus = new Focus(() => [owner], a.slack, () => a.clock.now);
  await focus.report({ status: null, pause_until: T0 + 25 * 60 + 10 });
  assert.ok(a.calls.includes("snooze 26"));
  await focus.report({ status: null, pause_until: null });
  assert.equal(a.calls.at(-1), "end snooze");

  const b = account({ snoozeUntil: T0 + 7200 });
  const kept = new Focus(() => [owner], b.slack, () => b.clock.now);
  await kept.report({ status: null, pause_until: T0 + 600 });
  await kept.report({ status: null, pause_until: null });
  assert.equal(b.state.snoozeUntil, T0 + 7200);
  assert.ok(!b.calls.some((call) => call.startsWith("snooze") || call === "end snooze"));
});

test("a failed call is retried, and workspaces without a user token are skipped", async () => {
  const a = account();
  const focus = new Focus(() => [{ ...owner, teamId: "T0", userToken: undefined }, owner], a.slack, () => a.clock.now);
  const errors: unknown[] = [];
  const original = console.error;
  console.error = (...args) => { errors.push(args); };
  try {
    a.fail();
    await focus.report(status(T0 + 3600));
  } finally {
    console.error = original;
  }
  assert.equal(a.state.text, "");
  assert.equal(errors.length, 1);
  assert.doesNotMatch(String(errors[0]), /user|bot/);
  await focus.sync();
  assert.equal(a.state.text, "Focusing with Zenosyne");
});

test("installations saved before user tokens still load", (t) => {
  const dir = mkdtempSync(join(tmpdir(), "zenosyne-focus-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const path = join(dir, "installations.json");
  const { userToken: _, ...old } = owner;
  writeFileSync(path, JSON.stringify({ clientId: "client", installations: [old] }));
  assert.equal(new Installations(path, "client").all()[0].userToken, undefined);
});

test("the socket takes the desktop app's requests privately and answers ok", async (t) => {
  const dir = mkdtempSync(join(tmpdir(), "zenosyne-focus-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  assert.equal(socketPath({ XDG_RUNTIME_DIR: dir }), join(dir, "zenosyne-slack.sock"));
  const path = socketPath({ XDG_RUNTIME_DIR: dir });
  const a = account();
  const focus = new Focus(() => [owner], a.slack, () => a.clock.now);
  const server = await startFocusSocket(path, focus);
  t.after(() => server.close());
  assert.equal(statSync(path).mode & 0o777, 0o600);
  await assert.rejects(startFocusSocket(path, focus), /Another/);

  const send = (body: string) => new Promise<string>((resolve, reject) => {
    const socket = createConnection(path);
    let reply = "";
    socket.on("data", (chunk) => { reply += chunk; });
    socket.on("end", () => resolve(reply));
    socket.on("error", reject);
    socket.end(body);
  });
  assert.equal(await send(JSON.stringify(status(T0 + 3600))), "ok");
  await focus.sync();
  assert.equal(a.state.text, "Focusing with Zenosyne");
  assert.match(await send("nonsense"), /^error/);
});
