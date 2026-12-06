// Changes the Slack status and pauses notifications while Zenosyne says a time
// block or a routine is under way.
//
// The desktop app works out what it wants (see `core/src/slack.rs`) and sends
// it to a Unix socket here, on change and every 20 seconds while it wants
// anything. Each workspace whose owner connected with the user scopes gets
// the change through their own token.
//
// Everything is undone when the app asks for nothing, or stops asking: a
// report older than a minute counts as nothing. A status that was there
// before comes back; a status or a snooze the person changed in the
// meantime is left alone. Every change carries the end time Zenosyne gave,
// so Slack clears it by itself even if this bridge stops too.

import { chmodSync, unlinkSync } from "node:fs";
import { createConnection, createServer, type Server } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { WebClient } from "@slack/web-api";
import type { Installation } from "./installations.ts";

/** The socket's name in the runtime directory, as in `zenosyne_core::slack::SOCKET`. */
export const SOCKET = "zenosyne-slack.sock";
/** A report older than this means Zenosyne is no longer running. */
export const STALE_MS = 60_000;
/** How often the wanted state is checked against Slack without a new report. */
const TICK_MS = 15_000;
const MAX_REQUEST = 64 * 1024;
/** Snooze end times Slack reports are rounded to the minute. */
const SNOOZE_SLACK_S = 90;

export type Wanted = {
  status: { text: string; emoji: string; until: number } | null;
  pause_until: number | null;
};

const NOTHING: Wanted = { status: null, pause_until: null };

export function socketPath(env: NodeJS.ProcessEnv = process.env): string {
  return join(env.XDG_RUNTIME_DIR || tmpdir(), SOCKET);
}

const time = (v: unknown): v is number => typeof v === "number" && Number.isSafeInteger(v) && v > 0;

/** Reads a request from the desktop app; throws on anything else. */
export function parseWanted(text: string): Wanted {
  const v = JSON.parse(text) as Record<string, unknown> | null;
  if (!v || typeof v !== "object" || Array.isArray(v)) throw new Error("expected an object");
  const status = v.status as Record<string, unknown> | null | undefined;
  if (status != null && (typeof status !== "object" || typeof status.text !== "string" ||
      typeof status.emoji !== "string" || !/^:[a-z0-9_+-]+:$/.test(status.emoji) ||
      !time(status.until))) {
    throw new Error("invalid status");
  }
  if (v.pause_until != null && !time(v.pause_until)) throw new Error("invalid pause_until");
  return {
    // Slack refuses a status longer than 100 characters.
    status: status ? { text: Array.from(status.text as string).slice(0, 100).join(""), emoji: status.emoji as string, until: status.until as number } : null,
    pause_until: (v.pause_until as number | null | undefined) ?? null,
  };
}

type Profile = { text: string; emoji: string; expiration: number };

/** What this bridge changed in one workspace, so it can be undone. */
type Applied = {
  status?: { text: string; emoji: string; until: number; previous: Profile | null };
  /** `ours` is false when a longer snooze was already on and left alone. */
  pause?: { until: number; ours: boolean; endtime: number };
};

/** The Slack methods used, with the owner's token. */
export type SlackUser = {
  getProfile(token: string): Promise<Profile>;
  setProfile(token: string, profile: Profile): Promise<void>;
  dndInfo(token: string): Promise<{ enabled: boolean; endtime: number }>;
  snooze(token: string, minutes: number): Promise<number>;
  endSnooze(token: string): Promise<void>;
};

export function slackUser(client = new WebClient(undefined, { retryConfig: { retries: 2 }, timeout: 15_000 })): SlackUser {
  return {
    async getProfile(token) {
      const { profile } = await client.users.profile.get({ token });
      return { text: profile?.status_text ?? "", emoji: profile?.status_emoji ?? "",
        expiration: profile?.status_expiration ?? 0 };
    },
    async setProfile(token, p) {
      await client.users.profile.set({ token,
        profile: { status_text: p.text, status_emoji: p.emoji, status_expiration: p.expiration } });
    },
    async dndInfo(token) {
      // For the token's own user Slack also reports the snooze, which the
      // SDK's response type leaves out.
      const info = await client.dnd.info({ token }) as { snooze_enabled?: boolean; snooze_endtime?: number };
      return { enabled: !!info.snooze_enabled, endtime: info.snooze_endtime ?? 0 };
    },
    async snooze(token, minutes) {
      const result = await client.dnd.setSnooze({ token, num_minutes: minutes });
      return result.snooze_endtime ?? 0;
    },
    async endSnooze(token) {
      await client.dnd.endSnooze({ token });
    },
  };
}

export class Focus {
  private wanted: Wanted = NOTHING;
  private reportedAt = 0;
  private readonly applied = new Map<string, Applied>();
  private readonly lastError = new Map<string, string>();
  private queue: Promise<void> = Promise.resolve();
  private readonly installations: () => readonly Installation[];
  private readonly slack: SlackUser;
  private readonly now: () => number;

  constructor(installations: () => readonly Installation[], slack: SlackUser, now = Date.now) {
    this.installations = installations;
    this.slack = slack;
    this.now = now;
  }

  /** A request from the desktop app. Applied before the returned promise settles. */
  report(wanted: Wanted): Promise<void> {
    this.wanted = wanted;
    this.reportedAt = this.now();
    return this.sync();
  }

  /** Brings every workspace in line with what is wanted, one pass at a time. */
  sync(): Promise<void> {
    this.queue = this.queue.then(() => this.apply());
    return this.queue;
  }

  private current(): Wanted {
    return this.now() - this.reportedAt > STALE_MS ? NOTHING : this.wanted;
  }

  private async apply(): Promise<void> {
    const wanted = this.current();
    for (const entry of this.installations()) {
      if (!entry.userToken) continue;
      const applied = this.applied.get(entry.teamId) ?? {};
      this.applied.set(entry.teamId, applied);
      try {
        await this.applyStatus(entry.userToken, applied, wanted);
        await this.applyPause(entry.userToken, applied, wanted);
        this.lastError.delete(entry.teamId);
      } catch (error) {
        // SDK errors can carry request credentials: log only Slack's code.
        const code = (error as { data?: { error?: string } }).data?.error ??
          (error as { code?: string }).code ?? "unknown error";
        if (this.lastError.get(entry.teamId) !== code) {
          this.lastError.set(entry.teamId, code);
          console.error(`Could not update Slack status or notifications in workspace ${entry.teamId}: ${code}. Retrying.`);
        }
      }
    }
  }

  private async applyStatus(token: string, applied: Applied, wanted: Wanted) {
    const want = wanted.status;
    const have = applied.status;
    if (want) {
      if (have && have.text === want.text && have.emoji === want.emoji && have.until === want.until) return;
      let previous = have?.previous ?? null;
      if (!have) {
        const profile = await this.slack.getProfile(token);
        const ours = profile.text === want.text && profile.emoji === want.emoji;
        previous = ours || (!profile.text && !profile.emoji) ? null : profile;
      }
      await this.slack.setProfile(token, { text: want.text, emoji: want.emoji, expiration: want.until });
      applied.status = { ...want, previous };
    } else if (have) {
      const profile = await this.slack.getProfile(token);
      if (profile.text === have.text && profile.emoji === have.emoji) {
        const now = this.now() / 1000;
        const previous = have.previous;
        const restore = previous && (previous.expiration === 0 || previous.expiration > now + 60);
        await this.slack.setProfile(token, restore ? previous : { text: "", emoji: "", expiration: 0 });
      }
      delete applied.status;
    }
  }

  private async applyPause(token: string, applied: Applied, wanted: Wanted) {
    const until = wanted.pause_until;
    const have = applied.pause;
    if (until) {
      if (have?.until === until) return;
      const info = await this.slack.dndInfo(token);
      const oursOn = !!have?.ours && info.enabled && Math.abs(info.endtime - have.endtime) <= SNOOZE_SLACK_S;
      if (info.enabled && !oursOn && info.endtime >= until) {
        applied.pause = { until, ours: false, endtime: info.endtime };
        return;
      }
      const minutes = Math.max(1, Math.ceil((until * 1000 - this.now()) / 60_000));
      const endtime = await this.slack.snooze(token, minutes);
      applied.pause = { until, ours: true, endtime };
    } else if (have) {
      if (have.ours) {
        const info = await this.slack.dndInfo(token);
        if (info.enabled && Math.abs(info.endtime - have.endtime) <= SNOOZE_SLACK_S) {
          await this.slack.endSnooze(token);
        }
      }
      delete applied.pause;
    }
  }
}

/** Whether something already listens on the socket. */
function listening(path: string): Promise<boolean> {
  return new Promise((resolve) => {
    const socket = createConnection(path);
    socket.once("connect", () => { socket.destroy(); resolve(true); });
    socket.once("error", () => resolve(false));
  });
}

/** Listens for the desktop app's requests. Each is one JSON object; the reply is `ok`. */
export async function startFocusSocket(path: string, focus: Focus): Promise<Server> {
  if (await listening(path)) throw new Error(`Another Zenosyne Slack bridge is listening on ${path}.`);
  try { unlinkSync(path); } catch { /* no stale socket */ }
  const server = createServer((socket) => {
    const chunks: Buffer[] = [];
    let size = 0;
    socket.setTimeout(5_000, () => socket.destroy());
    socket.on("data", (chunk: Buffer) => {
      size += chunk.length;
      if (size > MAX_REQUEST) { socket.end("error: too large"); socket.destroy(); return; }
      chunks.push(chunk);
    });
    socket.on("end", () => {
      let wanted: Wanted;
      try {
        wanted = parseWanted(Buffer.concat(chunks).toString("utf8"));
      } catch (error) {
        socket.end(`error: ${(error as Error).message}`);
        return;
      }
      // Answer at once: Slack calls can be slow, and the app only needs to
      // know its request arrived.
      socket.end("ok");
      void focus.report(wanted);
    });
    socket.on("error", () => {});
  });
  await new Promise<void>((resolve, reject) => {
    server.once("error", reject);
    server.listen(path, () => { server.off("error", reject); resolve(); });
  });
  chmodSync(path, 0o600);
  const tick = setInterval(() => void focus.sync(), TICK_MS);
  tick.unref();
  server.on("close", () => clearInterval(tick));
  return server;
}
