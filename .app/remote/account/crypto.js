// Случайные значения и отпечатки. Ключи и коды нигде не хранятся: только их SHA-256.
export const hex = (bytes) => [...new Uint8Array(bytes)].map((byte) => byte.toString(16).padStart(2, "0")).join("");
export const random = () => hex(crypto.getRandomValues(new Uint8Array(32)));
export const sha256 = (text) => crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
export const bytes = (text) => Uint8Array.from(atob(text), (sign) => sign.charCodeAt(0));
export const digest = async (text) => hex(await sha256(text));

/** Проверочное значение PKCE S256. */
export const challenge = async (verifier) =>
  btoa(String.fromCharCode(...new Uint8Array(await sha256(verifier)))).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
