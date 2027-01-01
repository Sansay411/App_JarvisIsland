// What Cloudflare runs: the public API and, for our own bot only, the door to
// subscriptions. `Subscriptions` has no address: only a Worker of this account
// with a service binding can call it.
import { WorkerEntrypoint } from "cloudflare:workers";
import { balance, grant } from "./subs";

export { default } from "./index";

export class Subscriptions extends WorkerEntrypoint<Env> {
  grant(source: string, until: number): Promise<string> {
    return grant(this.env.DB, this.env.TOKEN_SECRET, source, until, Date.now());
  }
  /** Dollars left for the model: the bot sells nothing while there are none. */
  balance(): Promise<number> {
    return balance(this.env.DEEPSEEK_KEY);
  }
}
