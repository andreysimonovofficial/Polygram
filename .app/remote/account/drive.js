// Доступ к Google Диску владельца для копии его заметок. Решение: ADR-027.
// Polygram видит на Диске только файлы, которые создал сам. Долгий ключ остаётся здесь, устройство получает часовой.
import { bytes, random } from "./crypto.js";
import { driveToken, revoke } from "./google.js";
import { keep } from "./once.js";

export const LOGIN_MS = 10 * 60_000;

export class Drive {
  constructor(ctx, env) {
    this.ctx = ctx;
    this.env = env;
  }

  async linked() { return (await this.ctx.storage.get("drive")) !== undefined; }

  async answer(action) {
    switch (action) {
      case "start": {
        const ticket = random();
        await keep(this.env, `ticket.${ticket}`, { account: this.ctx.id.toString(), email: await this.ctx.storage.get("email") }, LOGIN_MS);
        return { url: `https://account.polygram.id/drive?ticket=${ticket}` };
      }
      case "token": return this.token();
      case "unlink": return { ok: true, changed: await this.forget() };
      default: return null;
    }
  }

  async token() {
    const stored = await this.ctx.storage.get("drive");
    if (!stored) return { linked: false };
    const answer = await driveToken(this.env, await this.open(stored));
    if (answer.token) return { linked: true, ...answer };
    if (!answer.refused) return { linked: true, error: true };
    // Владелец сам закрыл доступ в аккаунте Google. Пока шёл запрос, доступ могли открыть заново.
    const now = await this.ctx.storage.get("drive");
    if (now?.sealed !== stored.sealed) return { linked: now !== undefined, error: true };
    await this.ctx.storage.delete("drive");
    return { linked: false, changed: true };
  }

  async keep(token) { await this.ctx.storage.put("drive", await this.seal(token)); }

  /** Доступ закрывается и у Google. */
  async forget() {
    const stored = await this.ctx.storage.get("drive");
    if (!stored) return false;
    await this.ctx.storage.delete("drive");
    this.ctx.waitUntil(this.open(stored).then(revoke).catch(() => {}));
    return true;
  }

  /** Ключ шифрования складывается из секрета сервиса и номера аккаунта: одной базы для чтения мало. */
  async cipher() {
    const secret = await crypto.subtle.importKey("raw", new TextEncoder().encode(this.env.GOOGLE_CLIENT_SECRET), "HKDF", false, ["deriveKey"]);
    const info = new TextEncoder().encode(`polygram-drive:${this.ctx.id}`);
    return crypto.subtle.deriveKey({ name: "HKDF", hash: "SHA-256", salt: new Uint8Array(32), info }, secret,
      { name: "AES-GCM", length: 256 }, false, ["encrypt", "decrypt"]);
  }

  async seal(text) {
    const iv = crypto.getRandomValues(new Uint8Array(12));
    const sealed = new Uint8Array(await crypto.subtle.encrypt({ name: "AES-GCM", iv }, await this.cipher(), new TextEncoder().encode(text)));
    return { iv: btoa(String.fromCharCode(...iv)), sealed: btoa(String.fromCharCode(...sealed)) };
  }

  async open({ iv, sealed }) {
    return new TextDecoder().decode(await crypto.subtle.decrypt({ name: "AES-GCM", iv: bytes(iv) }, await this.cipher(), bytes(sealed)));
  }
}
