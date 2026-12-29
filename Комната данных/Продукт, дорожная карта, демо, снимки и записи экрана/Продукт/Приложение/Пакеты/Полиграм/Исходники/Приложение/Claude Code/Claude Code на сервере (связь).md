[[Claude Code на сервере (связь).md]]

Исходная папка: `.app/crates/polygram/src/app/claude/link/`.

Чат на ноутбуке поручает работу Claude Code, который стоит на сервере, а карта у обоих компьютеров одна. Почему так устроено: `.app/docs/DECISIONS/ADR-015-account-and-devices.md` и `ADR-016-one-map.md`.

# Как подключить

1. На каждом компьютере открыть «Настройки → Устройства» и войти через Google.
2. На сервере поставить галочку «Этот компьютер — сервер».

Больше ничего не нужно: компьютеры находят друг друга сами, чаты с «Отвечает Claude Code» работают на сервере. В том же разделе можно выбрать другое место. Третий и следующий компьютер один раз подтверждают ответом «Да, это мой» на уже работающем устройстве.

Если сервера нет в сети, задача ждёт его и переживает перезапуск Polygram. В чате есть кнопка «Выполнить здесь».

# Части

- `mod.rs` — выбор сервера, знакомство с ним и сообщения других устройств;
- `account.rs`, `api.rs`, `sign_in.rs` — вход через Google, список устройств и запросы к [[Сервис аккаунта.md]];
- `secure.rs` — общий ключ двух устройств и шифрование;
- `host.rs` — сторона сервера: кого принимать, запуск и остановка работы;
- `client.rs` — сторона ноутбука: отправляет поручение, раз в 1,5 секунды спрашивает о нём и до трёх минут пережидает обрыв связи;
- `map.rs` — доставка общей карты: забрать изменения, отправить свои, сообщить остальным;
- `files.rs` — приложенные к задаче файлы туда и готовые обратно: `.app/docs/DECISIONS/ADR-032-files-in-chats.md`;
- `note_images.rs` — вложения заметок: `ADR-031-note-attachments.md`;
- `cloud.rs` — копии карты в интернете и восстановление из них;
- `store.rs` — ключи в Диспетчере учётных данных Windows;
- `window.rs` — раздел «Устройства» в [[Окно настроек.md]] и вопрос «Это Ваш компьютер?».

Карту на разделы делит и объединяет `.app/crates/polygram/src/app/shared_map.rs`: [[Единая карта.md]].

Папка и сессии сервера хранятся отдельно от папки и сессий этого компьютера: продолжить чужую сессию нельзя даже при одинаковом пути.

# Тесты

- `signing_in_on_both_computers_is_enough` — после входа связь появляется сама и восстанавливается;
- `a_new_computer_waits_until_the_owner_recognises_it` — следующий компьютер ждёт владельца;
- `a_stolen_sign_in_cannot_become_the_first_device_or_the_server` — вошедший в чужой Google не получает ни сервер, ни задачи;
- `only_the_computer_itself_becomes_a_server_and_unticking_closes_it` — роль сервера решает только сам компьютер;
- `an_old_or_foreign_command_starts_nothing` — старая, чужая и неверная команда не выполняется;
- `both_sides_get_one_key_that_the_service_cannot_read`, `a_changed_or_foreign_message_is_dropped` — ключ и шифрование;
- `window_shows_devices_without_codes_and_extra_buttons` — в окне нет кодов и лишних кнопок;
- `the_laptop_and_the_server_keep_one_map` — общая карта через сервис аккаунта: первая отправка, работа без связи, большая карта, пропавшая карта, присоединение;
- `files_go_to_the_server_with_the_task_and_come_back_with_the_answer`, `the_server_takes_files_into_its_own_folder_and_gives_only_named_ones` — файлы туда и обратно;
- `a_copy_returns_from_the_internet_unchanged`, `copies_are_sent_only_with_consent_and_only_when_the_map_changed` — копии в интернете;
- `a_task_waits_for_the_sleeping_server_or_runs_here_by_choice` — ожидание сервера и работа на этом компьютере.

Теги: #Безопасность #Интерфейс #Код #Модуль #Секрет #Тест

[[Claude Code в чатах.md]]
[[Подключение Claude Code.md]]
[[Настройки Claude Code в чате.md]]
[[Решение 014 — Claude Code на сервере.md]]
[[Единая карта.md]]
