// Проверка сервиса аккаунта в настоящем движке Workers. Google подменён, наружу ничего не уходит.
import assert from "node:assert/strict";
import { createHash, randomBytes } from "node:crypto";
import { after, before, describe, it } from "node:test";
import { build } from "esbuild";
import { Miniflare, Response, convertV4MiniflareOptions } from "miniflare";

const ACCOUNT = "https://account.polygram.id";
const MCP = "https://mcp.polygram.id/mcp";
const b64 = (value) => Buffer.from(value).toString("base64url");
const s256 = (value) => createHash("sha256").update(value).digest("base64url");
let worker;
const revoked = new Set();

before(async () => {
  const { outputFiles } = await build({
    entryPoints: ["index.js"], bundle: true, format: "esm", write: false, external: ["cloudflare:*", "node:*"],
  });
  worker = new Miniflare(convertV4MiniflareOptions({
    modules: true,
    script: outputFiles[0].text,
    compatibilityDate: "2026-01-01",
    compatibilityFlags: ["global_fetch_strictly_public"],
    bindings: { GOOGLE_CLIENT_ID: "client", GOOGLE_CLIENT_SECRET: "test-only" },
    kvNamespaces: ["OAUTH_KV"],
    durableObjects: {
      ACCOUNT: { className: "Account", useSQLite: true },
      ONCE: { className: "Once", useSQLite: true },
    },
    ratelimits: {
      LIMIT: { namespace_id: "1", simple: { limit: 100000, period: 60 } },
      SIGN_IN_LIMIT: { namespace_id: "2", simple: { limit: 100000, period: 60 } },
    },
    // Код от подставного Google и есть сведения о вошедшем: тесты не мешают друг другу.
    async outboundService(request) {
      if (request.url === "https://oauth2.googleapis.com/revoke") {
        revoked.add(new URLSearchParams(await request.text()).get("token"));
        return new Response("{}");
      }
      if (request.url !== "https://oauth2.googleapis.com/token") return new Response("unexpected", { status: 500 });
      const form = new URLSearchParams(await request.text());
      if (form.get("client_secret") !== "test-only") return new Response("refused", { status: 400 });
      if (form.get("grant_type") === "refresh_token") {
        return revoked.has(form.get("refresh_token"))
          ? Response.json({ error: "invalid_grant" }, { status: 400 })
          : Response.json({ access_token: `ключ ${form.get("refresh_token")}`, expires_in: 3600 });
      }
      if (!form.get("code_verifier")) return new Response("refused", { status: 400 });
      const { refresh, scope } = JSON.parse(Buffer.from(form.get("code"), "base64url"));
      return Response.json({ id_token: `x.${form.get("code")}.x`, refresh_token: refresh, scope });
    },
  }));
  await worker.ready;
});
after(() => worker.dispose());

const go = (url, options = {}) => worker.dispatchFetch(url, { redirect: "manual", ...options });
const cookies = (response) => response.headers.getSetCookie().map((cookie) => cookie.split(";")[0]).join("; ");

/** Google возвращает человека назад; `change` портит ответ. */
async function google(started, user, change = {}, cookie = cookies(started)) {
  const asked = new URL(started.headers.get("Location"));
  assert.equal(asked.origin, "https://accounts.google.com");
  const claims = {
    iss: "https://accounts.google.com", aud: "client", sub: user, email: `${user}@example.com`, email_verified: true,
    exp: Date.now() / 1000 + 600, nonce: asked.searchParams.get("nonce"), ...change,
  };
  return go(`${ACCOUNT}/google?code=${b64(JSON.stringify(claims))}&state=${asked.searchParams.get("state")}`, { headers: { Cookie: cookie } });
}

const begin = (verifier) => go(`${ACCOUNT}/app?challenge=${s256(verifier)}&port=50123&state=0123456789abcdef`);
const exchange = (code, verifier, name) =>
  go(`${ACCOUNT}/app/token`, { method: "POST", body: JSON.stringify({ code, verifier, name }) });

async function signIn(user, name) {
  const verifier = b64(randomBytes(32));
  const back = new URL((await google(await begin(verifier), user)).headers.get("Location"));
  assert.equal(back.host, "127.0.0.1:50123");
  assert.equal(back.searchParams.get("state"), "0123456789abcdef");
  const answer = await exchange(back.searchParams.get("code"), verifier, name);
  assert.equal(answer.status, 200);
  return answer.json();
}

const call = (device, path, body) => go(`${ACCOUNT}/device/${path}`, {
  method: body ? "POST" : "GET", headers: { Authorization: `Bearer ${device.token}` }, body: body && JSON.stringify(body),
});
const list = async (device) => (await call(device, "list")).json();

/** Polygram на связи: отвечает своим именем и запоминает, что получил. */
async function connect(device, name) {
  const { webSocket } = await go(`${ACCOUNT}/device/connect`, { headers: { Authorization: `Bearer ${device.token}`, Upgrade: "websocket" } });
  const state = { got: [], changed: 0, closed: new Promise((resolve) => webSocket.addEventListener("close", ({ code }) => resolve(code))) };
  webSocket.addEventListener("message", ({ data }) => {
    const message = JSON.parse(data);
    if (message.kind === "changed") return state.changed++;
    state.got.push(message);
    webSocket.send(JSON.stringify({ id: message.id, status: 200, content_type: "application/json", body: `"${name}"` }));
  });
  webSocket.accept();
  return state;
}

/** Агент проходит весь путь: регистрация, согласие, Google, обмен кода. */
async function agent(user, decision = "approve") {
  const redirect = "https://claude.ai/api/mcp/auth_callback";
  const client = await (await go(`${ACCOUNT}/oauth/register`, {
    method: "POST", headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ client_name: "<b>Claude</b>", redirect_uris: [redirect], token_endpoint_auth_method: "none" }),
  })).json();
  const verifier = b64(randomBytes(32));
  const url = `${ACCOUNT}/authorize?` + new URLSearchParams({
    response_type: "code", client_id: client.client_id, redirect_uri: redirect, scope: "map", state: "s",
    code_challenge: s256(verifier), code_challenge_method: "S256", resource: MCP,
  });
  const page = await go(url);
  const html = await page.text();
  assert.ok(!html.includes("<b>Claude</b>"), "имя агента выводится без разметки");
  assert.ok(html.includes("claude.ai"));
  assert.equal(page.headers.get("X-Frame-Options"), "DENY");
  const form = new URLSearchParams({ handle: /name="handle" value="([^"]+)"/.exec(html)[1], decision });
  const post = (cookie) => go(url, { method: "POST", body: form.toString(), headers: { "Content-Type": "application/x-www-form-urlencoded", Cookie: cookie } });
  assert.equal((await post("")).status, 400, "чужой браузер не может согласиться за владельца");
  const agreed = await post(cookies(page));
  if (decision !== "approve") return new URL(agreed.headers.get("Location"));
  const back = new URL((await google(agreed, user)).headers.get("Location"));
  assert.equal(back.origin, "https://claude.ai");
  const answer = await go(`${ACCOUNT}/oauth/token`, {
    method: "POST", headers: { "Content-Type": "application/x-www-form-urlencoded" },
    body: new URLSearchParams({
      grant_type: "authorization_code", code: back.searchParams.get("code"), redirect_uri: redirect,
      client_id: client.client_id, code_verifier: verifier, resource: MCP,
    }).toString(),
  });
  assert.equal(answer.status, 200, await answer.clone().text());
  return (await answer.json()).access_token;
}

const ask = (token) => go(MCP, {
  method: "POST", headers: { "Content-Type": "application/json", ...(token ? { Authorization: `Bearer ${token}` } : {}) },
  body: '{"jsonrpc":"2.0","id":1,"method":"tools/list"}',
});

describe("аккаунт", { concurrency: true }, () => {
  it("вход привязан к браузеру и программе, код действует один раз", async () => {
    const verifier = b64(randomBytes(32));
    const started = await begin(verifier);
    assert.equal((await google(started, "eve", {}, "")).status, 400, "другой браузер");
    assert.equal((await google(started, "eve")).status, 400, "вход уже использован");
    const back = new URL((await google(await begin(verifier), "anna")).headers.get("Location"));
    const code = back.searchParams.get("code");
    assert.equal((await exchange(code, "другая программа", "x")).status, 400);
    assert.equal((await exchange(code, verifier, "x")).status, 400, "код сгорает после первой попытки");
    assert.equal((await go(`${ACCOUNT}/app?challenge=${s256("x")}&port=80&state=0123456789abcdef`)).status, 400);
  });

  it("поддельный ответ Google отклоняется", async () => {
    for (const change of [{ aud: "other" }, { nonce: "other" }, { iss: "https://evil.example" }, { exp: 1 }, { email_verified: false }, { sub: "" }]) {
      assert.equal((await google(await begin("v".repeat(43)), "anna", change)).status, 400, JSON.stringify(change));
    }
  });

  it("чужой аккаунт не видит устройства и не может им писать", async () => {
    const [laptop, server, stranger] = [await signIn("anna", " Ноутбук\n "), await signIn("anna", "Сервер"), await signIn("boris", "Чужой")];
    await call(server, "update", { server: true });
    const host = await connect(server, "сервер");
    const seen = await list(laptop);
    assert.equal(seen.email, "anna@example.com");
    assert.deepEqual(seen.devices.map(({ name, server, online }) => [name, server, online]), [["Ноутбук", false, false], ["Сервер", true, true]]);
    assert.ok(!JSON.stringify(seen).includes("token"));
    assert.deepEqual((await list(stranger)).devices.map(({ name }) => name), ["Чужой"]);
    assert.equal((await call(stranger, "send", { to: server.id, body: "x" })).status, 404);
    assert.deepEqual(await (await call(stranger, "remove", { id: server.id })).json(), { ok: false });

    const sent = await call(laptop, "send", { to: server.id, body: "привет", from: { name: "Подмена" } });
    assert.deepEqual(await sent.json(), { body: '"сервер"' });
    assert.deepEqual(host.got[0].from, { id: laptop.id, name: "Ноутбук" });
    assert.equal((await call(server, "send", { to: laptop.id, body: "x" })).status, 503, "ноутбук не в сети");

    // Ключ одного аккаунта не подходит к другому, даже если подставить чужой номер.
    const mixed = `pgd_${server.token.split("_")[1]}_${stranger.token.split("_")[2]}`;
    assert.equal((await call({ token: mixed }, "list")).status, 401);
  });

  it("отключённое устройство теряет связь и доступ сразу", async () => {
    const [laptop, lost] = [await signIn("vera", "Ноутбук"), await signIn("vera", "Потерянный")];
    const [socket, other] = [await connect(lost, "потерянный"), await connect(laptop, "ноутбук")];
    const before = other.changed;
    assert.deepEqual(await (await call(laptop, "remove", { id: lost.id })).json(), { ok: true });
    assert.equal(await socket.closed, 4003);
    assert.ok(other.changed > before, "остальные устройства узнают об отключении");
    assert.equal((await call(lost, "list")).status, 401);
    assert.equal((await go(`${ACCOUNT}/device/connect`, { headers: { Authorization: `Bearer ${lost.token}`, Upgrade: "websocket" } })).status, 401);
  });

  it("агент попадает только в карту того, кто вошёл", async () => {
    const [laptop, server, other] = [await signIn("gleb", "Ноутбук"), await signIn("gleb", "Сервер"), await signIn("dina", "Чужой")];
    await call(server, "update", { server: true });
    await connect(server, "карта сервера");
    await connect(laptop, "карта ноутбука");
    await connect(other, "чужая карта");
    const refused = await ask();
    assert.equal(refused.status, 401);
    assert.match(refused.headers.get("WWW-Authenticate"), /resource_metadata=/);
    assert.equal((await ask(laptop.token)).status, 401, "ключ устройства не заменяет доступ агента");

    const token = await agent("gleb");
    assert.equal(await (await ask(token)).json(), "карта сервера");
    await call(laptop, "remove", { id: server.id });
    assert.equal(await (await ask(token)).json(), "карта ноутбука");
    await call(laptop, "remove", { id: laptop.id });
    assert.match((await (await ask(token)).json()).error.message, /не в сети/);
    assert.equal((await call({ token }, "list")).status, 401, "доступ агента не открывает список устройств");
  });

  it("отказ владельца возвращается агенту", async () => {
    assert.equal((await agent("gleb", "deny")).searchParams.get("error"), "access_denied");
  });
});

describe("Google Диск", () => {
  const scope = "openid https://www.googleapis.com/auth/drive.file";
  const start = async (device) => go((await (await call(device, "drive/start", {})).json()).url);
  const token = async (device) => (await call(device, "drive/token", {})).json();
  /** Устройство не ждёт, пока Google закроет доступ. */
  const closed = async (key) => {
    for (let wait = 0; wait < 100 && !revoked.has(key); wait++) await new Promise((done) => setTimeout(done, 20));
    assert.ok(revoked.has(key));
  };

  it("доступ открывает только владелец аккаунта, закрывается он и у Google", async () => {
    const [laptop, other] = [await signIn("disk", "Ноутбук"), await signIn("disk", "Сервер")];
    const { url } = await (await call(laptop, "drive/start", {})).json();
    const started = await go(url);
    const asked = new URL(started.headers.get("Location")).searchParams;
    assert.ok(asked.get("scope").endsWith("/auth/drive.file") && asked.get("access_type") === "offline");
    assert.equal((await go(url)).status, 400, "ссылка действует один раз");
    assert.equal((await google(started, "stranger", { refresh: "чужой", scope })).status, 400);
    assert.ok(revoked.has("чужой"));
    assert.equal((await google(await start(laptop), "disk", { refresh: "первый", scope }, "")).status, 400, "другой браузер");
    assert.equal((await google(await start(laptop), "disk", { refresh: "первый", scope: "openid" })).status, 400, "галочка снята");
    assert.deepEqual([(await list(laptop)).drive, await token(laptop)], [false, { linked: false }]);

    const socket = await connect(other, "сервер");
    assert.equal((await google(await start(laptop), "disk", { refresh: "свой", scope })).status, 200);
    assert.ok(socket.changed > 0, "остальные устройства узнают сразу");
    assert.equal((await list(other)).drive, true);
    assert.deepEqual(await token(other), { linked: true, token: "ключ свой", seconds: 3600 });
    assert.equal((await token(await signIn("disk-stranger", "Чужой"))).linked, false);

    await call(other, "drive/unlink", {});
    await closed("свой");
    assert.deepEqual(await token(laptop), { linked: false });
  });

  it("закрытый в Google доступ не считается открытым, а с последним устройством исчезает", async () => {
    const device = await signIn("disk-closed", "Ноутбук");
    await google(await start(device), "disk-closed", { refresh: "закрытый", scope });
    revoked.add("закрытый");
    assert.equal((await token(device)).linked, false);
    assert.equal((await list(device)).drive, false);
    await google(await start(device), "disk-closed", { refresh: "последний", scope });
    await call(device, "remove", {});
    await closed("последний");
  });
});

describe("копии карты", () => {
  const id = () => randomBytes(16).toString("hex");
  const put = async (device, id, part, data, last) =>
    (await call(device, "backup/put", { id, part, data: Buffer.from(data).toString("base64"), last })).status;
  const backups = async (device) => (await (await call(device, "backup/list", {})).json()).backups;

  it("новый компьютер владельца забирает копию целиком, чужой её не видит", async () => {
    const [laptop, stranger] = [await signIn("backup-owner", "Ноутбук"), await signIn("backup-stranger", "Чужой")];
    const [name, first, second] = [id(), randomBytes(700 * 1024), Buffer.from("конец")];
    assert.equal(await put(laptop, name, 0, first, false), 200);
    assert.deepEqual(await backups(laptop), [], "недосланная копия в списке не видна");
    assert.equal(await put(laptop, name, 1, second, true), 200);
    // Оба прежних компьютера пропали.
    await call(laptop, "remove", {});
    const fresh = await signIn("backup-owner", "Новый");
    const [known] = await backups(fresh);
    assert.equal(known.size, first.length + second.length);
    const parts = [];
    for (let part = 0, last = false; !last; part++) {
      const answer = await (await call(fresh, "backup/get", { id: known.id, part })).json();
      parts.push(Buffer.from(answer.data, "base64"));
      last = answer.last;
    }
    assert.ok(Buffer.concat(parts).equals(Buffer.concat([first, second])));
    assert.deepEqual(await backups(stranger), []);
    assert.equal((await call(stranger, "backup/get", { id: known.id, part: 0 })).status, 400);
    assert.equal((await go(`${ACCOUNT}/device/backup/list`, { method: "POST", body: "{}" })).status, 401);
    await call(fresh, "backup/clear", {});
    assert.deepEqual(await backups(fresh), []);
  });

  it("одновременные первые копии с двух компьютеров читаются обе", async () => {
    const devices = [await signIn("backup-race", "Первый"), await signIn("backup-race", "Второй")];
    const key = id();
    const results = await Promise.all([put(devices[0], key, 0, "a", true), call(devices[1], "backup/put", {
      id: id(), part: 0, data: Buffer.from("b").toString("base64"), last: true,
    }).then((answer) => answer.status)]);
    assert.deepEqual(results, [200, 200]);
    const read = [];
    for (const copy of await backups(devices[0])) {
      const { data } = await (await call(devices[1], "backup/get", { id: copy.id, part: 0 })).json();
      read.push(Buffer.from(data, "base64").toString());
    }
    assert.deepEqual(read.sort(), ["a", "b"]);
  });

  it("неверные части отклоняются, старые копии за один день не копятся", async () => {
    const device = await signIn("backup-prune", "Ноутбук");
    const name = id();
    assert.equal(await put(device, "../x", 0, "x", true), 400);
    assert.equal(await put(device, name, 1, "x", true), 400, "начало пропущено");
    assert.equal(await put(device, name, 0, randomBytes(701 * 1024), true), 400);
    assert.equal(await put(device, name, 0, "x", true), 200);
    assert.equal(await put(device, name, 1, "x", true), 400, "готовую копию нельзя дописать");
    for (let count = 0; count < 9; count++) assert.equal(await put(device, id(), 0, "y", true), 200);
    const kept = await backups(device);
    assert.ok(kept.length <= 6 && kept.length >= 5, String(kept.length));
  });
});
