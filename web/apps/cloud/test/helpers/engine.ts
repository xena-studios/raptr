// A fake engine and a fake app speaking the Link protocol over the real Worker and relay.

import {
  type ClientHello,
  clientFinish,
  type E2EChannel,
  engineAccept,
  engineAuthMessage,
  generateP256,
  rawPublic,
  signText,
} from "@raptr/protocol/link";
import { verifyLinkToken } from "../../src/link/token.ts";
import { type Machine, mustOpen, nowSec, Socket, type User } from "./api.ts";

/** Connects and authenticates an engine; resolves once the relay says ready. */
export async function connectEngine(
  machine: Machine,
  opts: { version?: string } = {},
): Promise<Socket> {
  const engine = await mustOpen(`/v1/machines/${machine.id}/engine`);
  const { nonce } = await engine.next("nonce");
  const ts = nowSec();
  engine.send({
    t: "auth",
    machine_id: machine.id,
    ts,
    sig: await signText(machine.key, engineAuthMessage(machine.id, ts, nonce)),
    ...(opts.version ? { version: opts.version } : {}),
  });
  await engine.next("ready");
  return engine;
}

export async function linkToken(user: User, machine: Machine): Promise<string> {
  const res = await user.api.post(`/v1/machines/${machine.id}/token`);
  if (res.status !== 200) throw new Error(`token: ${JSON.stringify(res.body)}`);
  return res.body.token;
}

/** Opens a client session socket with the user's cookie (or Bearer token, if set). */
export async function openClient(user: User, machine: Machine): Promise<Socket> {
  if (user.api.bearer)
    return mustOpen(`/v1/machines/${machine.id}/session`, {
      authorization: `Bearer ${user.api.bearer}`,
      "cf-connecting-ip": user.api.ip,
    });
  return mustOpen(`/v1/machines/${machine.id}/session`, {
    cookie: user.api.cookie ?? "",
    origin: "https://cloud.raptr.dev",
    "cf-connecting-ip": user.api.ip,
  });
}

/** The engine's side of accepting a session: check the token like the real engine would. */
export async function engineAcceptOpen(
  engine: Socket,
  machine: Machine,
  cloudPublicKey: CryptoKey,
) {
  const open = await engine.next("open");
  const v = await verifyLinkToken(open.token, {
    publicKey: cloudPublicKey,
    iss: "https://cloud.raptr.dev",
    aud: machine.id,
    now: nowSec(),
  });
  if (!v.ok) throw new Error(`engine refused the token: ${v.error}`);
  engine.send({ t: "opened", session: open.session });
  return { session: open.session as string, claims: v.claims };
}

/** A full session: open, E2E handshake on both ends. */
export async function openE2ESession(
  user: User,
  machine: Machine,
  engine: Socket,
  cloudPublicKey: CryptoKey,
): Promise<{
  client: Socket;
  session: string;
  clientChannel: E2EChannel;
  engineChannel: E2EChannel;
}> {
  const client = await openClient(user, machine);
  client.send({ t: "open", token: await linkToken(user, machine) });
  const { session, claims } = await engineAcceptOpen(engine, machine, cloudPublicKey);
  const opened = await client.next("opened");
  if (opened.session !== session) throw new Error("session ids differ");

  const ephemeral = await generateP256();
  const hello: ClientHello = { e2e: 1, epk: await rawPublic(ephemeral.publicKey) };
  client.send({ t: "data", body: JSON.stringify(hello) });
  const got = await engine.next("data");
  const { reply, channel: engineChannel } = await engineAccept({
    hello: JSON.parse(got.body),
    devicePub: claims.dk.pub,
    machineId: machine.id,
    session,
    machineKey: machine.key,
  });
  engine.send({ t: "data", session, body: JSON.stringify(reply) });
  const back = await client.next("data");
  const clientChannel = await clientFinish({
    reply: JSON.parse(back.body),
    ephemeral,
    devicePrivate: user.deviceKey.privateKey,
    machineId: machine.id,
    machinePublicKey: machine.publicKey,
    session,
  });
  return { client, session, clientChannel, engineChannel };
}

export { Socket };
