# ADR-001: Декомпозиция мега-компонентов и спагетти-кода

## Статус
Принято

## Контекст
В коде приложения Polygram presence большие файлы (>500 строк) со смешанными ответственностями:
- `crates/polygram/src/app/interaction/add_metric.rs` (749 строк) — модальное окно + парсинг значений + календарь + иконки типов
- `crates/canvas/src/lib.rs` (782 строк) — Canvas + Camera + ObjectRect + hit-testing + шрифты
- `crates/canvas/src/paint/object.rs` (624 строк) — рендер процесса + обложка + шапка + контейнеры + пунктир
- `crates/core/src/drag_domain.rs` (587 строк) — доменная логика дропа всех типов объектов в одном файле
- `crates/polygram/src/app/drag.rs` (536 строк) — жизненный цикл драга + free_cell + контейнерный драг
- `crates/polygram/src/app/ui_event.rs` (468 строк) — все события CentralPanel в одном файле
- `crates/polygram/src/app/interaction/cover_modal.rs` (401 строк) — модальное окно + список иконок + сетка + предпросмотр

## Решение
Разбить каждый большой файл на маленькие модули по принципу «один файл — одна ответственность»:

### core/src/drag_domain.rs → модули:
- `free_cell.rs` — поиск свободной клетки, целевой объект, противоположное направление
- `metric_drop.rs` — дроп показателя между объектами
- `object_drop.rs` — точка входа для дропа любого объекта
- `dept_drop.rs` — дроп отдела
- `process_drop.rs` — дроп процесса
- `container_drop.rs` — дроп контейнера (Запрос/Результат)
- `metric_drop_object.rs` — дроп показателя как объекта

### canvas/src/lib.rs → модули:
- `camera.rs` — камера холста (смещение, зум)
- `object_rect.rs` — прямоугольник объекта в координатах сетки
- `hit_test.rs` — определение объекта/шапки/отдела под экранной позицией

### canvas/src/paint/object.rs → модули:
- `cover.rs` — обложка процесса (когда не наведено)
- `process_header.rs` — шапка процесса (иконка, название, #ID, статусы)

### polygram/src/app/drag.rs → модули:
- `free_cell.rs` — поиск свободной клетки внутри отдела
- `container_drag.rs` — драг контейнера/показателя как объекта

### polygram/src/app/ui_event.rs → модули:
- `click_handling.rs` — клики: выделение, добавление показателя, контекстное меню, переименование
- `metric_drag.rs` — перетаскивание показателя: соединение, реордер
- `selection_box.rs` — выделение рамкой

### polygram/src/app/interaction/add_metric.rs → модули:
- `type_icon.rs` — иконка типа, циклический перебор, парсинг значения
- `date_popup.rs` — popup-календарь с выбором времени

### polygram/src/app/interaction/cover_modal.rs → модули:
- `icon_list.rs` — все уникальные иконки Lucide
- `preview_block.rs` — карточка предпросмотра обложки
- `icon_grid.rs` — сетка иконок с поиском

## Последствия
- Плюс: каждая файловая единица имеет одну ответственность, улучшена читаемость и поддерживаемость
- Плюс: жёсткие зависимости между модулями уменьшены через явные интерфейсы
- Минус: увеличено количество файлов, требуется навигация по модулям
- Минус: временное увеличение количества предупреждений о неиспользуемых импортах

## Связанные ADR
Нет

## Дата
2026-11-27

## Продолжение — 17 декабря 2026 года

После добавления Sidebar и шаблонного производства основные мега-компоненты переместились в `production`, `voice` и `Engine`. Выполнен второй этап механической декомпозиции без изменения форматов сохранения и поведения:

- `production/mod.rs` оставлен композиционным корнем. Сохраняемая модель вынесена в `model.rs`, оперативное состояние — в `state.rs`, планирование — в `scheduler.rs`, один запуск — в `run.rs`, завершение — в `completion.rs`, управление — в `control.rs`, запросы иерархии — в `query.rs`, статус — в `status.rs`, чат — в `chat.rs`, экскурсия — в `tour.rs`, папка результатов — в `folder.rs`, PNG — в `artifact_io.rs`, запрос Добычи — в `prompt.rs`, открытие пути — в `open_path.rs`.
- `voice.rs` оставлен композиционным корнем. Конфигурация, состояние, JSON-протокол, жизненный цикл процессов, входящие события и связь с приложением разнесены по `voice/config.rs`, `state.rs`, `protocol.rs`, `process.rs`, `inbox.rs`, `app_bridge.rs`. Удаление события по-прежнему выполняется только после durable-сохранения.
- `engine.rs` разделён на `engine/apply.rs`, `journal.rs`, `projection.rs`, `virtual_input.rs`. Публичный путь `VirtualInputState`, журнал команд и partial-prefix semantics `apply_batch` сохранены.
- Диспетчер `commands/mod.rs` освобождён от реализации команд среды выполнения и виртуального ввода: они находятся в `commands/runtime.rs` и `commands/virtual_input.rs`. Сохраняемый `Command` и его serde-схема не разделялись.
- Общий генератор идентификаторов перенесён из модели источников в `app/id.rs`; производство, голос, Sidebar, MCP и действия больше не зависят от `sources::model` ради этой утилиты.

Следующие крупные узлы после этого этапа: группировка полей `PolygramApp`, разделение `persistence.rs`, `sidebar/chat.rs`, `drag.rs`, `ui_event.rs`, внешнего `mcp/server.rs` и крупных окон interaction/sources. Их декомпозиция должна продолжаться малыми механическими переносами с прогоном регрессионных тестов, а не одновременной сменой алгоритмов.


## Продолжение — 30 декабря 2026 года

Третий этап, перед 0.1.18: механические переносы без изменения поведения и формата сохранения.

- Поля `PolygramApp` собраны по смыслу: `DragState` (`drag.rs`), `MenuState` (`interaction/mod.rs`), `CameraSeen` (`ui_event.rs`), `OpenedDialogs` и `RenameState` (`dialogs.rs`), `Startup` (`native_window.rs`).
- `ui_event.rs::handle_canvas_panel` стал порядком шагов кадра, сами шаги — отдельные методы. Перенос узлов лежит в `drag/objects.rs`; Отдел под указателем ищет одна функция `department_under`.
- Крупные файлы оставлены корнями своих тем, части вынесены в дочерние модули: `persistence`, `navigation`, `claude`, `sources`, `meetings`, `mcp/commands`, `node_agents`, `voice/app_bridge`, `sidebar/{state,sessions,chat,meeting,process,notes,note_editor,note_files,note_text,result_report}`, внешний `mcp/server`.
- Голос: правила речи — `voice/poly_rules.py`, описания инструментов — `voice/tool_list.py`; `gemini_live.py` и `gemini_tools.py` только ведут звонок и выполняют команды.

Осталось длинным: `note_editor::show`, `process::show`, `tick_claude`, `render_widget_content`. Они делятся вместе с ближайшей правкой своей темы.
