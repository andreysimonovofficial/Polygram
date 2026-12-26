// Страницы входа. Всё, что прислал агент, выводится только через escape.
const escape = (value) => String(value).replace(/[&<>"']/g, (char) => `&#${char.charCodeAt(0)};`);

const page = (title, body) => `<!doctype html><html lang="ru"><meta charset="utf-8">
<meta name="viewport" content="width=device-width"><meta name="color-scheme" content="dark light">
<title>${escape(title)}</title>
<style>body{font:16px/1.5 Inter,system-ui,sans-serif;max-width:26rem;margin:15vh auto;padding:0 1rem}button{font:inherit;padding:.5rem 1rem;margin-right:.5rem}</style>
<h1>${escape(title)}</h1>${body}</html>`;

const SAFE = {
  "Content-Type": "text/html; charset=utf-8",
  "Cache-Control": "no-store",
  "Referrer-Policy": "no-referrer",
  "X-Frame-Options": "DENY",
  "Content-Security-Policy": "default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'; base-uri 'none'",
};

export const message = (title, text, status = 200) => new Response(page(title, `<p>${escape(text)}</p>`), { status, headers: SAFE });

/** Согласие владельца до перехода в Google: кто просит доступ и куда он будет отправлен. */
export function consent(details, { handle, headers }) {
  const origin = details.clientDomain
    ? `Сайт приложения: <b>${escape(details.clientDomain)}</b>.`
    : "Приложение назвало себя само, имя не проверено.";
  const local = details.redirectIsLoopback
    ? "<p><b>Доступ получит программа на этом компьютере.</b> Продолжайте, только если сами сейчас её подключаете.</p>" : "";
  headers.set("Content-Type", SAFE["Content-Type"]);
  headers.set("Referrer-Policy", SAFE["Referrer-Policy"]);
  return new Response(page("Доступ к карте Polygram", `<p><b>${escape(details.clientName)}</b> просит читать и менять Вашу карту. ${origin}</p>
<p>Доступ будет отправлен на <b>${escape(details.redirectHost)}</b>.</p>${local}
<form method="post"><input type="hidden" name="handle" value="${escape(handle)}">
<button name="decision" value="approve">Войти через Google</button><button name="decision" value="deny">Отказать</button></form>`), { headers });
}
