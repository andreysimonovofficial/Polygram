// Копии карты владельца. Хранятся зашифрованными здесь, а ключ — отдельно, в KV: утечка одного хранилища ничего не раскрывает.
// Получить копию может только устройство, на котором владелец вошёл через Google. Решение: ADR-017.
import { digest, random } from "./crypto.js";

const MAX_PART = 700 * 1024;
const MAX_PARTS = 64;
const MAX_KEPT = 35;
/** Все копии одного аккаунта вместе. Самая новая остаётся всегда. */
const MAX_TOTAL = 300 * 1024 * 1024;
const DAY = 24 * 3600_000;
/** Столько последних копий хранится всегда, из более старых — по одной за день, но не дольше 30 дней. */
const RECENT = 5;

const bytes = (text) => Uint8Array.from(atob(text), (sign) => sign.charCodeAt(0));
const base64 = (data) => {
  let text = "";
  for (let at = 0; at < data.length; at += 0x8000) text += String.fromCharCode(...data.subarray(at, at + 0x8000));
  return btoa(text);
};

export class Backups {
  constructor(ctx, env) {
    this.ctx = ctx;
    this.env = env;
    this.sql = ctx.storage.sql;
    this.sql.exec(`CREATE TABLE IF NOT EXISTS backup (
      id TEXT PRIMARY KEY, created INTEGER NOT NULL, size INTEGER NOT NULL, device TEXT NOT NULL, done INTEGER NOT NULL DEFAULT 0)`);
    this.sql.exec("CREATE TABLE IF NOT EXISTS backup_part (id TEXT NOT NULL, part INTEGER NOT NULL, data BLOB NOT NULL, PRIMARY KEY (id, part))");
  }

  async answer(action, me, body) {
    switch (action) {
      case "list": return { backups: this.list() };
      case "put": return this.put(me, body);
      case "get": return this.get(body);
      case "clear": return this.clear();
      default: return null;
    }
  }

  list() {
    return this.sql.exec("SELECT id, created, size, device FROM backup WHERE done = 1 ORDER BY created DESC, rowid DESC").toArray();
  }

  /** Два компьютера могут прислать первую копию одновременно, а ключ должен быть один. */
  async key() {
    this.cached ??= this.loadKey();
    try {
      return await this.cached;
    } catch (error) {
      this.cached = undefined;
      throw error;
    }
  }

  async loadKey() {
    const name = `backup-key:${this.ctx.id}`;
    const print = await this.ctx.storage.get("backup-key");
    let secret = await this.env.OAUTH_KV.get(name);
    if (!secret && !print) {
      secret = random();
      await this.env.OAUTH_KV.put(name, secret);
      await this.ctx.storage.put("backup-key", await digest(secret));
    } else if (secret && !print) {
      // Прошлая попытка прервалась между двумя записями: ключ уже есть, копий с ним ещё нет.
      await this.ctx.storage.put("backup-key", await digest(secret));
    } else if (!secret || (await digest(secret)) !== print) {
      // KV отдаёт новую запись не сразу. Новый ключ сделал бы прежние копии нечитаемыми.
      throw new Error("backup key is not ready");
    }
    const raw = Uint8Array.from(secret.match(/../g), (pair) => parseInt(pair, 16));
    return crypto.subtle.importKey("raw", raw, "AES-GCM", false, ["encrypt", "decrypt"]);
  }

  cipher(id, part, iv) { return { name: "AES-GCM", iv, additionalData: new TextEncoder().encode(`${id}:${part}`) }; }

  /** Копия приходит частями и появляется в списке, только когда пришла целиком. */
  async put(me, { id, part, data, last }) {
    if (!/^[0-9a-f]{32}$/.test(id ?? "") || !Number.isInteger(part) || part < 0 || part >= MAX_PARTS || typeof data !== "string") return null;
    const plain = bytes(data);
    if (!plain.length || plain.length > MAX_PART) return null;
    const iv = crypto.getRandomValues(new Uint8Array(12));
    const sealed = new Uint8Array(await crypto.subtle.encrypt(this.cipher(id, part, iv), await this.key(), plain));
    const [known] = this.sql.exec("SELECT device, done FROM backup WHERE id = ?", id).toArray();
    const { count } = this.sql.exec("SELECT COUNT(*) AS count FROM backup_part WHERE id = ?", id).one();
    if (known ? known.done || known.device !== me.name || part !== count : part !== 0) return null;
    const stored = new Uint8Array(iv.length + sealed.length);
    stored.set(iv);
    stored.set(sealed, iv.length);
    this.ctx.storage.transactionSync(() => {
      if (!known) {
        // Недосланные копии места не занимают.
        for (const { id } of this.sql.exec("SELECT id FROM backup WHERE done = 0").toArray()) this.remove(id);
        this.sql.exec("INSERT INTO backup (id, created, size, device) VALUES (?, ?, 0, ?)", id, Date.now(), me.name);
      }
      this.sql.exec("INSERT INTO backup_part (id, part, data) VALUES (?, ?, ?)", id, part, stored);
      this.sql.exec("UPDATE backup SET size = size + ?, done = ? WHERE id = ?", plain.length, last === true ? 1 : 0, id);
      if (last === true) this.prune();
    });
    return { ok: true };
  }

  async get({ id, part }) {
    const [row] = this.sql.exec(
      "SELECT data FROM backup_part JOIN backup USING (id) WHERE id = ? AND part = ? AND done = 1", String(id), Number(part) || 0).toArray();
    if (!row) return null;
    const stored = new Uint8Array(row.data);
    const iv = stored.slice(0, 12);
    const plain = await crypto.subtle.decrypt(this.cipher(id, Number(part) || 0, iv), await this.key(), stored.slice(12));
    const { count } = this.sql.exec("SELECT COUNT(*) AS count FROM backup_part WHERE id = ?", id).one();
    return { data: base64(new Uint8Array(plain)), last: (Number(part) || 0) + 1 >= count };
  }

  prune(now = Date.now()) {
    const days = new Set();
    let total = 0;
    this.list().forEach(({ id, created, size }, index) => {
      const day = Math.floor(created / DAY);
      const wanted = index < RECENT || (!days.has(day) && index < MAX_KEPT && now - created < 30 * DAY);
      const keep = wanted && (index === 0 || total + size <= MAX_TOTAL);
      days.add(day);
      if (keep) total += size;
      else this.remove(id);
    });
  }

  remove(id) {
    this.sql.exec("DELETE FROM backup_part WHERE id = ?", id);
    this.sql.exec("DELETE FROM backup WHERE id = ?", id);
  }

  /** Владелец передумал хранить копии. */
  clear() {
    this.sql.exec("DELETE FROM backup_part");
    this.sql.exec("DELETE FROM backup");
    return { ok: true };
  }
}
