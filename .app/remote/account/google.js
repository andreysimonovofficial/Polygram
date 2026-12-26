// Вход через Google: код меняется на подписанные сведения о человеке напрямую у Google.
import { challenge } from "./crypto.js";

const AUTHORIZE = "https://accounts.google.com/o/oauth2/v2/auth";
const TOKEN = "https://oauth2.googleapis.com/token";
const ISSUERS = ["https://accounts.google.com", "accounts.google.com"];

export class SignInError extends Error {}

const REDIRECT = "https://account.polygram.id/google";

export async function googleUrl(env, { state, nonce, verifier }) {
  const url = new URL(AUTHORIZE);
  url.search = new URLSearchParams({
    client_id: env.GOOGLE_CLIENT_ID,
    redirect_uri: REDIRECT,
    response_type: "code",
    scope: "openid email",
    state,
    nonce,
    code_challenge: await challenge(verifier),
    code_challenge_method: "S256",
    prompt: "select_account",
  });
  return url.href;
}

/** Кто вошёл. Аккаунт определяет постоянный номер `sub`: почту можно сменить или передать. */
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
  const claims = decode((await answer.json()).id_token);
  const valid =
    ISSUERS.includes(claims?.iss) &&
    claims.aud === env.GOOGLE_CLIENT_ID &&
    claims.exp * 1000 > Date.now() &&
    claims.nonce === nonce &&
    typeof claims.sub === "string" && claims.sub !== "" &&
    claims.email_verified === true;
  if (!valid) throw new SignInError("Ответ Google не прошёл проверку. Начните ещё раз.");
  return { id: `google-${claims.sub}`, email: String(claims.email) };
}

function decode(token) {
  try {
    const part = token.split(".")[1].replace(/-/g, "+").replace(/_/g, "/");
    return JSON.parse(new TextDecoder().decode(Uint8Array.from(atob(part), (char) => char.charCodeAt(0))));
  } catch {
    return null;
  }
}
