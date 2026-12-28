// Вход через Google: код меняется на подписанные сведения о человеке напрямую у Google.
import { bytes, challenge } from "./crypto.js";

const AUTHORIZE = "https://accounts.google.com/o/oauth2/v2/auth";
const TOKEN = "https://oauth2.googleapis.com/token";
const ISSUERS = ["https://accounts.google.com", "accounts.google.com"];

/** Только файлы, которые Polygram создал сам. */
const DRIVE = "https://www.googleapis.com/auth/drive.file";

export class SignInError extends Error {}

const REDIRECT = "https://account.polygram.id/google";

/** `drive` — почта владельца, у которого просят место на Диске. */
export async function googleUrl(env, { state, nonce, verifier, drive }) {
  const url = new URL(AUTHORIZE);
  url.search = new URLSearchParams({
    client_id: env.GOOGLE_CLIENT_ID,
    redirect_uri: REDIRECT,
    response_type: "code",
    scope: drive ? `openid email ${DRIVE}` : "openid email",
    state,
    nonce,
    code_challenge: await challenge(verifier),
    code_challenge_method: "S256",
    ...(drive ? { prompt: "consent", access_type: "offline", login_hint: drive } : { prompt: "select_account" }),
  });
  return url.href;
}

/** Кто вошёл и, если просили, ключ к его Диску. Аккаунт определяет постоянный номер `sub`: почту можно сменить или передать. */
export async function googleUser(env, code, { nonce, verifier }) {
  const answer = await fetch(TOKEN, {
    method: "POST",
    body: new URLSearchParams({
      client_id: env.GOOGLE_CLIENT_ID,
      client_secret: env.GOOGLE_CLIENT_SECRET,
      code,
      code_verifier: verifier,
      grant_type: "authorization_code",
      redirect_uri: REDIRECT,
    }),
  });
  if (!answer.ok) throw new SignInError("Google не подтвердил вход. Начните ещё раз.");
  // Подпись не нужна: ответ пришёл по TLS прямо от Google (OpenID Connect Core, 3.1.3.7).
  const { id_token, refresh_token, scope } = await answer.json();
  const claims = decode(id_token);
  const valid =
    ISSUERS.includes(claims?.iss) &&
    claims.aud === env.GOOGLE_CLIENT_ID &&
    claims.exp * 1000 > Date.now() &&
    claims.nonce === nonce &&
    typeof claims.sub === "string" && claims.sub !== "" &&
    claims.email_verified === true;
  if (!valid) throw new SignInError("Ответ Google не прошёл проверку. Начните ещё раз.");
  return {
    id: `google-${claims.sub}`,
    email: String(claims.email),
    // Человек мог снять галочку на странице Google.
    ...(refresh_token ? { refresh: refresh_token, drive: String(scope).split(" ").includes(DRIVE) } : {}),
  };
}

/** Часовой ключ Диска. `refused` — владелец закрыл доступ, просить нужно заново. */
export async function driveToken(env, refresh) {
  const answer = await fetch(TOKEN, {
    method: "POST",
    body: new URLSearchParams({
      client_id: env.GOOGLE_CLIENT_ID, client_secret: env.GOOGLE_CLIENT_SECRET, refresh_token: refresh, grant_type: "refresh_token",
    }),
  });
  const body = await answer.json().catch(() => ({}));
  if (answer.ok && typeof body.access_token === "string") return { token: body.access_token, seconds: Number(body.expires_in) || 0 };
  return { refused: body.error === "invalid_grant" };
}

export const revoke = (token) => fetch("https://oauth2.googleapis.com/revoke", { method: "POST", body: new URLSearchParams({ token }) });

function decode(token) {
  try {
    const part = token.split(".")[1].replace(/-/g, "+").replace(/_/g, "/");
    return JSON.parse(new TextDecoder().decode(bytes(part)));
  } catch {
    return null;
  }
}
