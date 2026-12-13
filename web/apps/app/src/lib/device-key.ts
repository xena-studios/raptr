// This browser's end-to-end key for Raptr Cloud: a P-256 ECDH key pair made once and kept
// in IndexedDB with a non-extractable private key, so page scripts can use it but never
// read it out. Its public half is registered with Cloud at sign-in and travels in every
// link token, so only this browser can finish a session's handshake. (The desktop app
// keeps its key in Rust, in a 0600 file in the data folder.)
import { generateP256, rawPublic } from "@raptr/protocol/link";

const DB = "raptr-cloud";
const STORE = "keys";
const KEY = "device";

function open(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const req = indexedDB.open(DB, 1);
    req.onupgradeneeded = () => req.result.createObjectStore(STORE);
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
}

function run<T>(
  mode: IDBTransactionMode,
  work: (store: IDBObjectStore) => IDBRequest<T>,
): Promise<T> {
  return open().then(
    (db) =>
      new Promise<T>((resolve, reject) => {
        const tx = db.transaction(STORE, mode);
        const req = work(tx.objectStore(STORE));
        tx.oncomplete = () => {
          db.close();
          resolve(req.result);
        };
        tx.onerror = () => {
          db.close();
          reject(tx.error);
        };
      }),
  );
}

let cached: Promise<CryptoKeyPair> | null = null;

/** This browser's key pair, made the first time it's asked for. */
export function deviceKeyPair(): Promise<CryptoKeyPair> {
  cached ??= (async () => {
    try {
      const saved = await run<CryptoKeyPair | undefined>("readonly", (s) => s.get(KEY));
      if (saved?.privateKey && saved.publicKey) return saved;
    } catch {
      // No IndexedDB (a private window in an old Safari): a key for this visit only.
    }
    const made = await generateP256(false);
    try {
      await run("readwrite", (s) => s.put(made, KEY));
    } catch {
      // Kept for this visit only; the next sign-in registers a new one.
    }
    return made;
  })();
  return cached;
}

/** The public key, as Cloud takes it (the raw point, base64url). */
export async function devicePublicKey(): Promise<string> {
  return rawPublic((await deviceKeyPair()).publicKey);
}

/** Forgets the key (signing out): the next sign-in makes a fresh one. */
export async function forgetDeviceKey(): Promise<void> {
  cached = null;
  try {
    await run("readwrite", (s) => s.delete(KEY));
  } catch {
    // Nothing kept.
  }
}
