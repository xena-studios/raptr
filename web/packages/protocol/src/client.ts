import type { Event, MethodName, Methods, SubscribeParams } from "./gen/protocol";
import { type Transport, toRpcError, type Unsubscribe } from "./transport";

type Params<M extends MethodName> = Methods[M]["params"];
type Result<M extends MethodName> = Methods[M]["result"];
/** Methods whose parameters are all optional can be called without any. */
type ParamsArg<M extends MethodName> =
  object extends Params<M> ? [params?: Params<M>] : [params: Params<M>];

/** The typed client: `raptr.call("start", { id })`. Every screen talks through one. */
export class RaptrClient {
  constructor(private readonly transport: Transport) {}

  async call<M extends MethodName>(method: M, ...[params]: ParamsArg<M>): Promise<Result<M>> {
    try {
      return (await this.transport.call(method, params ?? {})) as Result<M>;
    } catch (error) {
      throw toRpcError(error);
    }
  }

  /** The engine's events from now on, until the returned function is called. */
  subscribe(onEvent: (event: Event) => void, filter: Partial<SubscribeParams> = {}): Unsubscribe {
    return this.transport.subscribe({ console: true, stats: true, ...filter }, onEvent);
  }
}
