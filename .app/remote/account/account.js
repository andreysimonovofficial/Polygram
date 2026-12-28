// Один аккаунт: его устройства, их связь и доставка сообщений между ними.
// Чужого здесь нет: в объект попадают только с ключом его устройства или после входа владельца.
import { DurableObject } from "cloudflare:workers";
import { Backups } from "./backup.js";
import { digest, random } from "./crypto.js";
import { Drive } from "./drive.js";

const MAX_DEVICES = 20;
const ANSWER_MS = 60_000;
/** Устройство отключено владельцем: переподключаться нельзя. */
const REMOVED = 4003;
const REPLACED = 4001;

export const cleanName = (name) => String(name ?? "").replace(/[\p{C}\s]+/gu, " ").trim().slice(0, 60) || "Компьютер";

export class Account extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    this.pending = new Map();
    this.sql = ctx.storage.sql;
    this.sql.exec(`CREATE TABLE IF NOT EXISTS device (
      id TEXT PRIMARY KEY, name TEXT NOT NULL, server INTEGER NOT NULL DEFAULT 0,
      token TEXT NOT NULL, created INTEGER NOT NULL, seen INTEGER NOT NULL)`);
    this.backups = new Backups(ctx, env);
    this.drive = new Drive(ctx, env);
    ctx.setWebSocketAutoResponse(new WebSocketRequestResponsePair("ping", "pong"));
  }

  /** Новое устройство после входа владельца. Ключ показывается один раз, хранится его отпечаток. */
  async add(email, name) {
    if (this.rows().length >= MAX_DEVICES) return { error: "В аккаунте уже 20 устройств. Отключите ненужное." };
    await this.ctx.storage.put("email", email);
    const [id, secret, now] = [crypto.randomUUID(), random(), Date.now()];
    this.sql.exec("INSERT INTO device (id, name, token, created, seen) VALUES (?, ?, ?, ?, ?)", id, cleanName(name), await digest(secret), now, now);
    this.changed();
    return { id, email, token: `pgd_${this.ctx.id}_${secret}` };
  }

  /** Запрос устройства. Ключ проверяется здесь каждый раз, поэтому отключение действует сразу. */
  async fetch(request) {
    const token = await digest(request.headers.get("X-Device-Secret") ?? "");
    const me = this.rows().find((row) => row.token === token);
    if (!me) return Response.json({ error: "removed" }, { status: 401 });
    const path = new URL(request.url).pathname;
    if (path === "/device/connect") return this.connect(me);
    const body = request.method === "POST" ? await request.json().catch(() => ({})) : {};
    if (path.startsWith("/device/backup/")) {
      const answer = await this.backups.answer(path.slice("/device/backup/".length), me, body);
      return answer ? Response.json(answer) : Response.json({ error: "backup" }, { status: 400 });
    }
    if (path.startsWith("/device/drive/")) {
      const answer = await this.drive.answer(path.slice("/device/drive/".length));
      if (answer?.changed) this.changed();
      return answer ? Response.json(answer) : Response.json({ error: "drive" }, { status: 400 });
    }
    switch (path) {
      case "/device/list":
        return Response.json({
          email: await this.ctx.storage.get("email"), me: me.id, devices: this.list(), drive: await this.drive.linked(),
        });
      case "/device/update":
        if (body.name !== undefined) this.sql.exec("UPDATE device SET name = ? WHERE id = ?", cleanName(body.name), me.id);
        if (body.server !== undefined) this.sql.exec("UPDATE device SET server = ? WHERE id = ?", body.server === true ? 1 : 0, me.id);
        this.changed();
        return Response.json({ ok: true });
      case "/device/remove":
        return Response.json({ ok: this.remove(String(body.id ?? me.id)) });
      case "/device/send":
        return this.send(me, body);
      default:
        return new Response("Not found", { status: 404 });
    }
  }

  /** Владелец открыл доступ к своему Диску. Вход к этому времени проверен. */
  async linkDrive(token) {
    if (!this.rows().length) return false;
    await this.drive.keep(token);
    this.changed();
    return true;
  }

  /** Команда агента владельца: в Polygram на сервере, а без него — на последнее подключённое устройство. */
  async agent(headers, body) {
    const online = this.rows().filter((row) => this.socket(row.id));
    online.sort((a, b) => b.server - a.server || b.seen - a.seen);
    return online[0] ? this.ask(online[0].id, { kind: "map", headers, body }) : { offline: true };
  }

  async send(me, { to, body }) {
    if (to === me.id || typeof body !== "string" || !this.rows().some((row) => row.id === to)) {
      return Response.json({ error: "unknown" }, { status: 404 });
    }
    // Имя и номер отправителя ставит сервис: устройство не может назваться другим.
    const answer = await this.ask(to, { kind: "device", from: { id: me.id, name: me.name }, body });
    if (!answer.body) return Response.json({ error: "offline" }, { status: 503 });
    return Response.json({ body: answer.body });
  }

  rows() { return this.sql.exec("SELECT * FROM device ORDER BY created").toArray(); }

  list() {
    return this.rows().map(({ id, name, server, seen }) => ({ id, name, server: server === 1, seen, online: Boolean(this.socket(id)) }));
  }

  remove(id) {
    const known = this.rows().some((row) => row.id === id);
    this.sql.exec("DELETE FROM device WHERE id = ?", id);
    // Последнее устройство отключено: почта и доступ к Диску больше не нужны.
    if (!this.rows().length) {
      this.ctx.storage.delete("email");
      this.ctx.waitUntil(this.drive.forget());
    }
    for (const socket of this.ctx.getWebSockets(id)) this.close(socket, REMOVED, "removed");
    this.changed();
    return known;
  }

  socket(id) { return this.ctx.getWebSockets(id).find((socket) => socket.readyState === WebSocket.OPEN); }

  connect(me) {
    for (const socket of this.ctx.getWebSockets(me.id)) this.close(socket, REPLACED, "replaced");
    this.sql.exec("UPDATE device SET seen = ? WHERE id = ?", Date.now(), me.id);
    const [client, server] = Object.values(new WebSocketPair());
    this.ctx.acceptWebSocket(server, [me.id]);
    this.changed(me.id);
    return new Response(null, { status: 101, webSocket: client });
  }

  /** Список изменился: устройства на связи перечитывают его, отключённое сразу теряет и связь с Claude Code. */
  changed(except) {
    for (const row of this.rows()) {
      if (row.id === except) continue;
      try { this.socket(row.id)?.send(JSON.stringify({ id: "", kind: "changed" })); } catch {}
    }
  }

  async ask(device, message) {
    const socket = this.socket(device);
    if (!socket) return { offline: true };
    const id = crypto.randomUUID();
    const answer = await new Promise((resolve) => {
      const timer = setTimeout(() => resolve({ lost: true }), ANSWER_MS);
      this.pending.set(id, { socket, resolve: (value) => { clearTimeout(timer); resolve(value); } });
      try { socket.send(JSON.stringify({ id, ...message })); } catch { this.pending.get(id).resolve({ lost: true }); }
    });
    this.pending.delete(id);
    return answer;
  }

  webSocketMessage(socket, message) {
    let answer;
    try { answer = JSON.parse(message); } catch { return; }
    const waiting = this.pending.get(answer?.id);
    if (waiting?.socket !== socket || !Number.isInteger(answer.status) || answer.status < 200 || answer.status > 599) return;
    waiting.resolve({ status: answer.status, type: answer.content_type, body: answer.body });
  }

  webSocketClose(socket) {
    this.drop(socket);
    const [id] = this.ctx.getTags(socket);
    this.sql.exec("UPDATE device SET seen = ? WHERE id = ?", Date.now(), id);
    this.changed(id);
    try { socket.close(1000); } catch {}
  }

  webSocketError(socket) { this.drop(socket); }

  close(socket, code, reason) {
    this.drop(socket);
    try { socket.close(code, reason); } catch {}
  }

  drop(socket) {
    for (const waiting of this.pending.values()) if (waiting.socket === socket) waiting.resolve({ lost: true });
  }
}
