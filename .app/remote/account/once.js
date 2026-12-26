// Запись, которую можно забрать ровно один раз: незавершённый вход и одноразовый код.
import { DurableObject } from "cloudflare:workers";
import { digest } from "./crypto.js";

export class Once extends DurableObject {
  async put(value, ttl) {
    await this.ctx.storage.put("record", { value, until: Date.now() + ttl });
    await this.ctx.storage.setAlarm(Date.now() + ttl);
  }

  async take() {
    const record = await this.ctx.storage.get("record");
    await this.ctx.storage.deleteAll();
    return record && record.until > Date.now() ? record.value : null;
  }

  async alarm() { await this.ctx.storage.deleteAll(); }
}

const place = async (env, key) => env.ONCE.get(env.ONCE.idFromName(await digest(key)));
export const keep = async (env, key, value, ttl) => (await place(env, key)).put(value, ttl);
export const take = async (env, key) => (await place(env, key)).take();
