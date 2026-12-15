// Checking a passkey (a WebAuthn assertion): to sign in on its own, as the second step after
// an email link or a provider, or to confirm it's you before a sensitive change.
import { b64url, fromB64url, utf8 } from "@raptr/protocol/link";
import type { AuthenticationResponseJSON } from "@simplewebauthn/server";
import {
  generateAuthenticationOptions,
  verifyAuthenticationResponse,
} from "@simplewebauthn/server";
import type { Context } from "hono";
import type { AppEnv } from "./env.ts";
import { ApiError, appOrigins, now } from "./util.ts";

export const passkeyFailed = () =>
  new ApiError(400, "webauthn_failed", "That passkey didn't check out. Try again.");

/** Options for an assertion: any discoverable passkey, or (`userId`) only that account's. */
export async function assertionOptions(c: Context<AppEnv>, userId?: string) {
  const allow = userId
    ? (
        await c.env.DB.prepare("SELECT id, transports FROM passkeys WHERE user_id = ?")
          .bind(userId)
          .all<{ id: string; transports: string | null }>()
      ).results.map((r) => ({ id: r.id, transports: JSON.parse(r.transports ?? "[]") }))
    : undefined;
  return generateAuthenticationOptions({
    rpID: c.env.RP_ID,
    userVerification: "required",
    ...(allow ? { allowCredentials: allow } : {}),
  });
}

/** Checks an assertion against `challenge` (and, given `userId`, that it's that account's
 *  passkey); moves its counter on. Throws `webauthn_failed`. */
export async function verifyAssertion(
  c: Context<AppEnv>,
  raw: unknown,
  challenge: string,
  userId?: string,
): Promise<{ userId: string; passkeyId: string }> {
  if (typeof raw !== "object" || raw === null)
    throw new ApiError(400, "bad_request", '"response" is required.');
  const response = raw as AuthenticationResponseJSON;
  if (typeof response.id !== "string") throw passkeyFailed();
  const pk = await c.env.DB.prepare(
    "SELECT id, user_id, public_key, counter, transports FROM passkeys WHERE id = ?",
  )
    .bind(response.id)
    .first<{
      id: string;
      user_id: string;
      public_key: string;
      counter: number;
      transports: string | null;
    }>();
  if (!pk || (userId && pk.user_id !== userId)) throw passkeyFailed();
  const handle = response.response?.userHandle;
  if (handle && handle !== b64url(utf8(pk.user_id))) throw passkeyFailed();
  let newCounter: number;
  try {
    const v = await verifyAuthenticationResponse({
      response,
      expectedChallenge: challenge,
      expectedOrigin: appOrigins(c.env),
      expectedRPID: c.env.RP_ID,
      credential: {
        id: pk.id,
        publicKey: fromB64url(pk.public_key),
        counter: pk.counter,
        transports: JSON.parse(pk.transports ?? "[]"),
      },
      requireUserVerification: true,
    });
    if (!v.verified) throw passkeyFailed();
    newCounter = v.authenticationInfo.newCounter;
  } catch {
    throw passkeyFailed();
  }
  await c.env.DB.prepare("UPDATE passkeys SET counter = ?, last_used_at = ? WHERE id = ?")
    .bind(newCounter, now(), pk.id)
    .run();
  return { userId: pk.user_id, passkeyId: pk.id };
}
