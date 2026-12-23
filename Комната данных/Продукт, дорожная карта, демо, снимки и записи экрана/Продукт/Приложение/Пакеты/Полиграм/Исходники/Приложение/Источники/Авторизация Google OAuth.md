[[Авторизация Google OAuth.md]]

Исходный файл: `.app/crates/polygram/src/app/sources/oauth.rs`.

# Назначение

Файл подключает #Google к настольному приложению: открывает страницу согласия, принимает ответ на этом же компьютере, получает постоянный доступ на чтение и находит ресурсы Google Analytics 4.

# События и ресурсы

`GoogleAnalyticsProperty` хранит ID ресурса, его название и название аккаунта.

`OAuthEvent` — сообщение фонового потока:
- `Authorized` — доступ получен, внутри refresh token и необязательный client_secret;
- `Properties` — список ресурсов GA4 или ошибка поиска;
- `Failure` — вход не удался.

# Ход авторизации

1. `begin_authorization(client_id, scope, client_secret)` требует client ID и scope, открывает случайный локальный порт на `127.0.0.1` и создаёт одноразовые `state` и `verifier`.
2. `authorization_url` собирает адрес страницы Google с автономным доступом, обязательным согласием и защитой PKCE S256. client_secret в адрес не попадает.
3. Фоновый поток `finish_authorization` ждёт ответ браузера до 5 минут.
4. `read_callback` принимает только короткий GET-запрос, а `parse_callback_target` — только совпавший `state`. Чужой или испорченный запрос получает ошибку, ожидание продолжается. Отказ пользователя завершает вход.
5. `exchange_authorization_code_with_secret_and_endpoint` меняет код на access token и refresh token. Без refresh token вход считается неуспешным.
6. `discover_google_analytics_properties` постранично читает доступные ресурсы, убирает повторы и останавливается с ошибкой после 20 страниц.

Браузер получает короткую страницу «Вернитесь в Polygram».

# Безопасность

В сообщениях об ошибках код, `verifier`, токены и client_secret заменяются на `••••`. Файл ничего не сохраняет сам: секреты передаются в [[Точка входа источников.md]], которая кладёт их в хранилище Windows. `client_secret_from_stored_secret` достаёт ранее сохранённый секрет клиента для повторного входа.

# Вспомогательные функции

`pkce_challenge` и `random_hex` создают одноразовые значения; `form_body`, `append_query_parameter`, `parse_query`, `decode_query_component` и `hex_value` кодируют и читают параметры; `write_callback_response` отвечает браузеру; `parse_properties` разбирает список ресурсов.

# Девять тестов

- #Тест `pkce_challenge_uses_rfc_7636_s256_vector` — эталонное значение PKCE.
- `authorization_url_requests_offline_read_only_consent_with_pkce` — состав адреса и отсутствие секрета.
- `callback_query_decodes_code_and_rejects_malformed_encoding` — разбор кода, чужой state и отказ.
- `loopback_callback_accepts_only_the_expected_state` — локальный приём ответа.
- `discovers_ga4_properties_by_id_and_name` — ресурсы без повторов.
- `authorization_code_exchange_uses_pkce_without_a_client_secret` — обмен без секрета.
- `authorization_code_exchange_includes_optional_client_secret` — обмен с секретом.
- `stored_oauth_credentials_preserve_client_secret_for_refresh` — чтение сохранённого секрета.
- `lists_ga4_properties_across_pages_without_exposing_access_token` — чтение нескольких страниц.

Теги: #Google #Авторизация #OAuth #Секрет #API #HTTP #Сеть #Подключение #Тест #Модуль

[[Точка входа источников.md]]
[[Редактор источника.md]]
[[Фоновая синхронизация источников.md]]
[[Хранение ключей Поли.md]]
