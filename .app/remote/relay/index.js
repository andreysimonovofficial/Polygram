// Передаёт команды агента в Polygram того, чей ключ указан в запросе. Карту и ключи не хранит и не записывает.
// Выбрать чужой Polygram нельзя: адресат вычисляется только из ключа, а ключ случайный, 256 бит.
import { DurableObject } from "cloudflare:workers";

const KEY = /^Bearer (pg_[0-9a-f]{64})$/;
const MAX_BODY = 1024 * 1024;
const ANSWER_MS = 60_000;
const FORWARDED = ["accept", "content-type", "mcp-protocol-version", "mcp-session-id", "mcp-method", "mcp-name"];

const text = (status, message, headers = {}) => new Response(message, { status, headers: { "Cache-Control": "no-store", ...headers } });

// Ошибка в виде ответа MCP: агент показывает её человеку, а не «сервер недоступен».
function failure(body, message) {
  let id;
  try { id = JSON.parse(body)?.id; } catch {}
  if (id === undefined || id === null) return new Response(null, { status: 202 });
  return Response.json({ jsonrpc: "2.0", id, error: { code: -32000, message } }, { headers: { "Cache-Control": "no-store" } });
}

export default {
  async fetch(request, env) {
    const { pathname } = new URL(request.url);
    if (pathname === "/health") return text(200, "OK");
    if (pathname !== "/mcp" && pathname !== "/host") return text(404, "Not found");
    const { success } = await env.LIMIT.limit({ key: request.headers.get("CF-Connecting-IP") || "unknown" });
    if (!success) return text(429, "Too many requests");
    const key = KEY.exec(request.headers.get("Authorization") || "")?.[1];
    if (!key) return text(401, "Unauthorized", { "WWW-Authenticate": "Bearer" });
    if (pathname === "/host" && request.headers.get("Upgrade")?.toLowerCase() !== "websocket") return text(426, "WebSocket required");
    if (pathname === "/mcp" && request.method !== "POST") return text(405, "Method not allowed", { Allow: "POST" });
    if (Number(request.headers.get("Content-Length") || 0) > MAX_BODY) return text(413, "Too large");
    const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(key));
    const name = [...new Uint8Array(digest)].map((byte) => byte.toString(16).padStart(2, "0")).join("");
    // Ключ дальше не передаётся: ни в Polygram, ни в хранилище.
    const inner = new Request(request);
    inner.headers.delete("Authorization");
    return env.LINK.get(env.LINK.idFromName(name)).fetch(inner);
  },
};

export class Link extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    this.pending = new Map();
    ctx.setWebSocketAutoResponse(new WebSocketRequestResponsePair("ping", "pong"));
  }

  async fetch(request) {
    if (new URL(request.url).pathname === "/host") return this.connect();
    const body = await request.text();
    if (body.length > MAX_BODY) return text(413, "Too large");
    const host = this.ctx.getWebSockets().find((socket) => socket.readyState === WebSocket.OPEN);
    if (!host) return failure(body, "Polygram не в сети. Открой Polygram на компьютере и повтори. Команда не выполнена.");

    const id = crypto.randomUUID();
    const headers = Object.fromEntries(FORWARDED.map((name) => [name, request.headers.get(name)]).filter(([, value]) => value));
    const answer = await new Promise((resolve) => {
      const timer = setTimeout(() => resolve(null), ANSWER_MS);
      this.pending.set(id, { host, resolve: (value) => { clearTimeout(timer); resolve(value); } });
      try { host.send(JSON.stringify({ id, headers, body })); } catch { this.pending.get(id).resolve(null); }
    });
    this.pending.delete(id);
    if (!answer) return failure(body, "Связь с Polygram прервалась. Команда могла выполниться: сначала перечитай карту.");
    return new Response(answer.body || null, {
      status: answer.status,
      headers: { "Cache-Control": "no-store", ...(answer.content_type ? { "Content-Type": answer.content_type } : {}) },
    });
  }

  connect() {
    // Один ключ — один открытый Polygram: команда не может попасть в другую карту.
    for (const socket of this.ctx.getWebSockets()) socket.close(4001, "replaced");
    const [client, server] = Object.values(new WebSocketPair());
    this.ctx.acceptWebSocket(server);
    return new Response(null, { status: 101, webSocket: client });
  }

  webSocketMessage(socket, message) {
    let answer;
    try { answer = JSON.parse(message); } catch { return; }
    const waiting = this.pending.get(answer?.id);
    if (waiting?.host === socket && Number.isInteger(answer.status) && answer.status >= 200 && answer.status < 600) waiting.resolve(answer);
  }

  webSocketClose(socket, code) {
    this.drop(socket);
    try { socket.close(code === 1005 || code === 1006 ? 1000 : code); } catch {}
  }

  webSocketError(socket) { this.drop(socket); }

  drop(socket) {
    for (const waiting of this.pending.values()) if (waiting.host === socket) waiting.resolve(null);
  }
}
