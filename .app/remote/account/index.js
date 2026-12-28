// Аккаунт Polygram: вход людей через Google, устройства и доступ агентов к карте владельца. ADR-015.
import {
  AuthorizationError, CimdFetchError, OAuthAuthorizationServer, OAuthResourceServer, authorizationErrorRedirect,
} from "@cloudflare/workers-oauth-provider";
import { Account } from "./account.js";
import { challenge, digest, random } from "./crypto.js";
import { LOGIN_MS } from "./drive.js";
import { SignInError, googleUrl, googleUser, revoke } from "./google.js";
import { Once, keep, take } from "./once.js";
import { consent, message } from "./pages.js";

export { Account, Once };

const ISSUER = "https://account.polygram.id";
const RESOURCE = "https://mcp.polygram.id/mcp";
const SCOPE = "map";
const MAX_BODY = 1024 * 1024;
const CODE_MS = 60_000;
const COOKIE = "__Host-polygram-login";
const DEVICE = /^Bearer pgd_([0-9a-f]{64})_([0-9a-f]{64})$/;
const FORWARDED = ["accept", "content-type", "mcp-protocol-version", "mcp-session-id", "mcp-method", "mcp-name"];

const authorization = new OAuthAuthorizationServer({
  issuer: ISSUER,
  resources: [RESOURCE],
  scopesSupported: [SCOPE, "offline_access"],
  clientIdMetadataDocumentEnabled: true,
  clientRegistrationEndpoint: "/oauth/register",
  accessTokenTTL: 3600,
  refreshTokenIdleTTL: 30 * 24 * 3600,
});

const agents = new OAuthResourceServer({
  resourceMetadata: { resource: RESOURCE, authorization_servers: [ISSUER] },
  requiredScopes: [SCOPE],
  validateToken: (env) => (resource, token) => authorization.validateToken(resource, token, env),
  handler: { fetch: agent },
});

const text = (status, body, headers = {}) => new Response(body, { status, headers: { "Cache-Control": "no-store", ...headers } });
const account = (env, user) => env.ACCOUNT.get(env.ACCOUNT.idFromName(user));

export default {
  async fetch(request, env, ctx) {
    const { hostname, pathname } = new URL(request.url);
    if (pathname === "/health") return text(200, "OK");
    const signIn = hostname !== new URL(RESOURCE).hostname && !pathname.startsWith("/device/");
    const { success } = await (signIn ? env.SIGN_IN_LIMIT : env.LIMIT).limit({ key: request.headers.get("CF-Connecting-IP") || "unknown" });
    if (!success) return text(429, "Too many requests");
    if (Number(request.headers.get("Content-Length") || 0) > MAX_BODY) return text(413, "Too large");
    if (hostname === new URL(RESOURCE).hostname) return agents.fetch(request, env, ctx);
    try {
      if (pathname === "/authorize") return await authorize(request, env);
      if (pathname === "/google") return await google(request, env);
      if (pathname === "/app" && request.method === "GET") return await app(request, env);
      if (pathname === "/drive" && request.method === "GET") return await drive(request, env);
      if (pathname === "/app/token" && request.method === "POST") return await appToken(request, env);
      if (pathname.startsWith("/device/")) return await device(request, env);
    } catch (error) {
      if (error instanceof AuthorizationError && error.redirectTo) return Response.redirect(error.redirectTo, 302);
      if (error instanceof AuthorizationError || error instanceof CimdFetchError) {
        return message("Вход не удался", "Страница устарела или приложение не удалось проверить. Начните подключение заново.", 400);
      }
      if (error instanceof SignInError) return message("Вход не удался", error.message, 400);
      throw error;
    }
    return authorization.fetch(request, env, ctx);
  },
};

/** Агент просит доступ: сначала согласие владельца, затем Google. */
async function authorize(request, env) {
  const oauth = authorization.getOAuthApi(env);
  if (request.method === "GET") {
    const asked = await oauth.parseAuthRequest(request);
    return consent(await oauth.describeConsent(asked), await oauth.beginConsent(asked));
  }
  if (request.method !== "POST") return text(405, "Method not allowed", { Allow: "GET, POST" });
  const form = await request.formData();
  const handle = String(form.get("handle"));
  if (form.get("decision") !== "approve") {
    return new Response(null, { status: 302, headers: (await oauth.denyConsent(request, handle)).headers });
  }
  const approved = await oauth.approveConsent(request, handle, { scope: [SCOPE] });
  const secrets = { nonce: random(), verifier: random() };
  const { state, headers } = await oauth.beginUpstream(approved.request, { data: secrets, headers: approved.headers });
  headers.set("Location", await googleUrl(env, { state, ...secrets }));
  return new Response(null, { status: 302, headers });
}

/** Возврат из Google: сюда приходят и люди из Polygram, и люди, подключающие агента. */
async function google(request, env) {
  const { searchParams } = new URL(request.url);
  const state = searchParams.get("state") ?? "";
  if (state.startsWith("app.")) return appSignedIn(request, env, state);
  if (state.startsWith("drive.")) return driveAllowed(request, env, state);
  const oauth = authorization.getOAuthApi(env);
  const { request: asked, data, headers } = await oauth.finishUpstream(request);
  if (searchParams.get("error") || !searchParams.get("code")) {
    headers.set("Location", authorizationErrorRedirect(asked, "access_denied"));
    return new Response(null, { status: 302, headers });
  }
  const user = await googleUser(env, searchParams.get("code"), data);
  const { redirectTo } = await oauth.completeAuthorization({
    request: asked, userId: user.id, metadata: {}, scope: asked.scope, props: { user: user.id },
  });
  headers.set("Location", redirectTo);
  return new Response(null, { status: 302, headers });
}

/** Вход самого Polygram: программа открыла браузер и ждёт ответ на этом же компьютере (RFC 8252). */
async function app(request, env) {
  const query = new URL(request.url).searchParams;
  const [proof, port, back] = [query.get("challenge") ?? "", Number(query.get("port")), query.get("state") ?? ""];
  const valid = /^[\w-]{43}$/.test(proof) && Number.isInteger(port) && port >= 1024 && port <= 65535 && /^[\w-]{16,128}$/.test(back);
  if (!valid) return message("Вход не удался", "Откройте вход кнопкой в Polygram.", 400);
  return toGoogle(env, "app", { proof, port, back });
}

/** Отправляет человека в Google и запоминает, какой браузер начал вход. */
async function toGoogle(env, kind, login) {
  const [state, browser] = [`${kind}.${random()}`, random()];
  const secrets = { nonce: random(), verifier: random() };
  await keep(env, state, { ...login, ...secrets, browser: await digest(browser) }, LOGIN_MS);
  return new Response(null, { status: 302, headers: {
    Location: await googleUrl(env, { state, ...secrets, drive: login.email }),
    "Set-Cookie": `${COOKIE}=${browser}; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=${LOGIN_MS / 1000}`,
    "Cache-Control": "no-store",
  } });
}

async function fromGoogle(request, env, state) {
  const login = await take(env, state);
  const browser = new RegExp(`(?:^|; )${COOKIE}=([0-9a-f]{64})(?:;|$)`).exec(request.headers.get("Cookie") ?? "")?.[1];
  // Завершить вход может только тот браузер, который его начал.
  if (!login || !browser || (await digest(browser)) !== login.browser) {
    throw new SignInError("Страница входа устарела. Нажмите «Войти» в Polygram ещё раз.");
  }
  return login;
}

/** Устройство попросило доступ к Диску: открыть его может только владелец этого же аккаунта. */
async function drive(request, env) {
  const ticket = await take(env, `ticket.${new URL(request.url).searchParams.get("ticket")}`);
  if (!ticket) return message("Google Диск не подключён", "Страница устарела. Нажмите «Подключить» в Polygram ещё раз.", 400);
  return toGoogle(env, "drive", ticket);
}

async function driveAllowed(request, env, state) {
  const query = new URL(request.url).searchParams;
  const login = await fromGoogle(request, env, state);
  const failed = (reason) => message("Google Диск не подключён", reason, 400);
  if (query.get("error") || !query.get("code")) return failed("Доступ не разрешён. Заметки остаются на этом компьютере.");
  const user = await googleUser(env, query.get("code"), login);
  const owner = account(env, user.id);
  if (owner.id.toString() !== login.account) {
    if (user.refresh) await revoke(user.refresh);
    return failed("Это другой аккаунт Google. Выберите тот, с которым Вы вошли в Polygram.");
  }
  if (!user.refresh || !user.drive) return failed("На странице Google отметьте разрешение на файлы Polygram и повторите.");
  if (!(await owner.linkDrive(user.refresh))) return failed("Этот компьютер отключён от аккаунта. Войдите в Polygram снова.");
  return message("Google Диск подключён", "Вернитесь в Polygram, эту страницу можно закрыть.");
}

async function appSignedIn(request, env, state) {
  const query = new URL(request.url).searchParams;
  const login = await fromGoogle(request, env, state);
  const back = new URL(`http://127.0.0.1:${login.port}/`);
  back.searchParams.set("state", login.back);
  if (query.get("error") || !query.get("code")) {
    back.searchParams.set("error", "denied");
  } else {
    const user = await googleUser(env, query.get("code"), login);
    const code = random();
    await keep(env, `code.${code}`, { user, proof: login.proof }, CODE_MS);
    back.searchParams.set("code", code);
  }
  return new Response(null, { status: 302, headers: { Location: back.href, "Cache-Control": "no-store", "Referrer-Policy": "no-referrer" } });
}

/** Одноразовый код и проверочное значение, которое знает только начавшая вход программа, меняются на ключ устройства. */
async function appToken(request, env) {
  const { code, verifier, name } = await request.json().catch(() => ({}));
  const login = typeof code === "string" && typeof verifier === "string" ? await take(env, `code.${code}`) : null;
  if (!login || (await challenge(verifier)) !== login.proof) return text(400, "Invalid code");
  const added = await account(env, login.user.id).add(login.user.email, name);
  return Response.json(added, { status: added.error ? 409 : 200, headers: { "Cache-Control": "no-store" } });
}

async function device(request, env) {
  const key = DEVICE.exec(request.headers.get("Authorization") || "");
  if (!key) return text(401, "Unauthorized", { "WWW-Authenticate": "Bearer" });
  const socket = request.headers.get("Upgrade")?.toLowerCase() === "websocket";
  if (new URL(request.url).pathname === "/device/connect" && !socket) return text(426, "WebSocket required");
  let id;
  try { id = env.ACCOUNT.idFromString(key[1]); } catch { return text(401, "Unauthorized"); }
  const inner = new Request(request);
  inner.headers.delete("Authorization");
  inner.headers.set("X-Device-Secret", key[2]);
  return env.ACCOUNT.get(id).fetch(inner);
}

/** Команда агента с проверенным доступом. Адресат берётся только из доступа, выбрать чужую карту нельзя. */
async function agent(request, env, ctx) {
  if (request.method !== "POST") return text(405, "Method not allowed", { Allow: "POST" });
  if (!ctx.auth.scope.includes(SCOPE)) return text(403, "Forbidden");
  const body = await request.text();
  if (body.length > MAX_BODY) return text(413, "Too large");
  const headers = Object.fromEntries(FORWARDED.map((name) => [name, request.headers.get(name)]).filter(([, value]) => value));
  const answer = await account(env, ctx.props.user).agent(headers, body);
  if (answer.offline) return failure(body, "Polygram не в сети. Откройте Polygram на компьютере и повторите. Команда не выполнена.");
  if (answer.lost) return failure(body, "Связь с Polygram прервалась. Команда могла выполниться: сначала перечитайте карту.");
  return text(answer.status, answer.body || null, answer.type ? { "Content-Type": answer.type } : {});
}

/** Ошибка в виде ответа MCP: агент показывает её человеку, а не «сервер недоступен». */
function failure(body, reason) {
  let id;
  try { id = JSON.parse(body)?.id; } catch {}
  if (id === undefined || id === null) return text(202, null);
  return Response.json({ jsonrpc: "2.0", id, error: { code: -32000, message: reason } }, { headers: { "Cache-Control": "no-store" } });
}
