import { randomUUID } from "node:crypto";
import { existsSync, linkSync, mkdirSync, readFileSync, rmSync, unlinkSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { isAbsolute, join } from "node:path";
import { fileURLToPath } from "node:url";

const tokenFilename = ".slack-app-tokens.json";
const installationsFilename = ".slack-installations.json";
const runtimeDirectory = fileURLToPath(new URL("../", import.meta.url));

function xdgDirectory(path: string | undefined, home: string, fallback: string): string {
  return path && isAbsolute(path) ? path : join(home, fallback);
}

function storageDirectory(env: NodeJS.ProcessEnv): string {
  return join(xdgDirectory(env.XDG_STATE_HOME, env.HOME || homedir(), ".local/state"), "zenosyne", "slack");
}

function migrateFile(source: string, destination: string): boolean {
  let contents: Buffer;
  try {
    contents = readFileSync(source);
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === "ENOENT") return false;
    throw error;
  }

  const temp = `${destination}.${randomUUID()}.tmp`;
  try {
    writeFileSync(temp, contents, { mode: 0o600, flag: "wx" });
    // Publish the completed copy without replacing a file created concurrently.
    linkSync(temp, destination);
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === "EEXIST") return true;
    throw error;
  } finally {
    rmSync(temp, { force: true });
  }
  unlinkSync(source);
  return true;
}

/** Create the data directory and move state from earlier releases on first use. */
export function prepareStorage(env: NodeJS.ProcessEnv = process.env): void {
  const directory = storageDirectory(env);
  const home = env.HOME || homedir();
  const legacyData = join(xdgDirectory(env.XDG_DATA_HOME, home, ".local/share"), "zenosyne", "slack");
  const legacyConfig = join(xdgDirectory(env.XDG_CONFIG_HOME, home, ".config"), "zenosyne", "slack");
  mkdirSync(directory, { recursive: true, mode: 0o700 });

  for (const filename of [tokenFilename, installationsFilename]) {
    const destination = join(directory, filename);
    if (existsSync(destination)) continue;
    for (const sourceDirectory of [legacyData, legacyConfig, runtimeDirectory]) {
      const source = join(sourceDirectory, filename);
      if (source !== destination && migrateFile(source, destination)) break;
    }
  }
}

export type Config = {
  oauth: {
    clientId: string;
    clientSecret: string;
    redirectUri: string;
    port: number;
    installationsFile: string;
  };
  appToken: string;
  appRotation: {
    refreshToken: string;
    clientId: string;
    clientSecret: string;
    tokenFile: string;
  };
  zenosyneBin: string;
  zenosyneTimeoutMs: number;
};

function required(env: NodeJS.ProcessEnv, name: string): string {
  const value = env[name]?.trim();
  if (!value) {
    throw new Error(
      `Missing ${name}. Copy .env.example to .env and fill in the Slack tokens.`,
    );
  }
  return value;
}

function timeout(env: NodeJS.ProcessEnv): number {
  const raw = env.ZENOSYNE_TIMEOUT_MS?.trim();
  if (!raw) return 30_000;
  const value = Number(raw);
  return Number.isFinite(value) && value > 0 ? value : 30_000;
}

/**
 * Reads the configuration from the environment. Kept as a function (rather
 * than a module-level constant) so importing this file never fails when the
 * Slack tokens are absent, which keeps the helpers unit-testable.
 */
export function loadConfig(env: NodeJS.ProcessEnv = process.env): Config {
  const appToken = required(env, "SLACK_APP_TOKEN");
  const refreshToken = required(env, "SLACK_APP_REFRESH_TOKEN");
  if (!appToken.startsWith("xoxe.")) throw new Error("SLACK_APP_TOKEN must be a rotating app token.");
  const clientId = required(env, "SLACK_CLIENT_ID");
  const clientSecret = required(env, "SLACK_CLIENT_SECRET");
  const redirectUri = required(env, "SLACK_REDIRECT_URI");
  const directory = storageDirectory(env);
  let oauth: Config["oauth"];
  {
    const url = new URL(redirectUri);
    if (url.protocol !== "https:" || url.pathname !== "/slack/oauth/callback" ||
        url.search || url.hash || url.username || url.password) {
      throw new Error("SLACK_REDIRECT_URI must be https://your-host/slack/oauth/callback.");
    }
    const port = Number(env.SLACK_OAUTH_PORT ?? "3000");
    if (!Number.isInteger(port) || port < 1 || port > 65535) {
      throw new Error("SLACK_OAUTH_PORT must be between 1 and 65535.");
    }
    oauth = {
      clientId: clientId,
      clientSecret: clientSecret,
      redirectUri, port,
      installationsFile: join(directory, installationsFilename),
    };
  }
  return {
    oauth,
    appToken,
    appRotation: {
        refreshToken,
        clientId: clientId,
        clientSecret: clientSecret,
        tokenFile: join(directory, tokenFilename),
    },
    zenosyneBin: env.ZENOSYNE_BIN?.trim() || "zenosyne",
    zenosyneTimeoutMs: timeout(env),
  };
}
