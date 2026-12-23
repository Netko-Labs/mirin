/** The Ed25519 key that signs an app's releases, as base64 PKCS #8. */
import { readFile, writeFile } from "node:fs/promises";
import { validateAppId } from "./app-directories.ts";

export interface SigningKey {
  privateKey: CryptoKey;
  /** Raw 32 bytes as base64, for the app's `publicKey`. */
  publicKey: string;
}

const KEYCHAIN = "Mirin update signing key";
const NOT_FOUND = 44;

async function signingKey(secret: string): Promise<SigningKey> {
  const pkcs8 = Buffer.from(secret.trim(), "base64");
  const privateKey = await crypto.subtle
    .importKey("pkcs8", pkcs8, "Ed25519", true, ["sign"])
    .catch(() => {
      throw new Error("The signing key is not one that keygen made");
    });
  const { x = "" } = await crypto.subtle.exportKey("jwk", privateKey);
  return { privateKey, publicKey: Buffer.from(x, "base64url").toString("base64") };
}

async function readKeychain(id: string): Promise<string | undefined> {
  const query = ["find-generic-password", "-s", KEYCHAIN, "-a", id, "-w"];
  const found = Bun.spawn(["/usr/bin/security", ...query], { stdout: "pipe", stderr: "ignore" });
  const secret = (await new Response(found.stdout).text()).trim();
  const code = await found.exited;
  // A locked Keychain must not look like a missing key.
  if (code === NOT_FOUND) return undefined;
  if (code !== 0 || !secret) throw new Error("Could not read the signing key from the Keychain");
  return secret;
}

/** The secret goes through stdin, so it never shows in the process list. */
async function writeKeychain(id: string, secret: string): Promise<void> {
  if (await readKeychain(id))
    throw new Error("This app already has a key here, and installed copies trust only that one");
  const store = Bun.spawn(["/usr/bin/security", "-i"], {
    stdin: "pipe",
    stdout: "ignore",
    stderr: "ignore",
  });
  store.stdin.write(`add-generic-password -s "${KEYCHAIN}" -a ${id} -w ${secret}\n`);
  await store.stdin.end();
  await store.exited;
  if ((await readKeychain(id)) !== secret) throw new Error("The Keychain did not keep the key");
}

/** Without a file the key goes to the Mac's login Keychain. Returns its public half. */
export async function createSigningKey(id: string, file?: string): Promise<string> {
  validateAppId(id);
  if (!file && process.platform !== "darwin") throw new Error("Provide --out for the key file");
  const pair = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]);
  if (!("privateKey" in pair)) throw new Error("Expected a key pair");
  const pkcs8 = await crypto.subtle.exportKey("pkcs8", pair.privateKey);
  const secret = Buffer.from(pkcs8).toString("base64");
  if (file) await writeFile(file, `${secret}\n`, { mode: 0o600, flag: "wx" });
  else await writeKeychain(id, secret);
  return (await signingKey(secret)).publicKey;
}

/** `MIRIN_UPDATE_KEY` first, for a build server, then the file, then the Keychain. */
export async function readSigningKey(id: string, file?: string): Promise<SigningKey> {
  const secret =
    process.env.MIRIN_UPDATE_KEY ??
    (file
      ? await readFile(file, "utf8")
      : process.platform === "darwin"
        ? await readKeychain(id)
        : undefined);
  if (!secret) throw new Error("No signing key for this app. Make one with mirin-metal keygen");
  return signingKey(secret);
}

export async function sealPayload(payload: Uint8Array, key: CryptoKey): Promise<string> {
  const signature = await crypto.subtle.sign("Ed25519", key, new Uint8Array(payload));
  return JSON.stringify({
    payload: Buffer.from(payload).toString("base64"),
    signature: Buffer.from(signature).toString("base64"),
  });
}
