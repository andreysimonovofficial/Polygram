[[Шрифт JetBrains Mono обычное.md]]

Исходный файл: `.app/crates/canvas/assets/fonts/JetBrainsMono-Regular.ttf`.

Бинарный файл моноширинного #Шрифт JetBrains Mono, начертание Regular (400). Он не содержит исполняемой логики и не редактируется как текст.

[[Встроенные шрифты.md]] включает его в crate через `include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf")` в константу `JETBRAINS_MONO_REGULAR`. При инициализации байты регистрируются в egui как `jetbrains_mono_regular`; одноимённое `FontFamily::Name` использует этот #Шрифт первым, а затем стандартные monospace fallback. Встроенный тест регистрации проверяет положительную ширину глифа `A`, подтверждая пригодность данных для egui.

Лицензия и обязательные уведомления описаны в [[Лицензия JetBrains Mono.md]].

Теги: #Ассет #Интерфейс #Отображение #Ресурс #Холст #Шрифт

[[Встроенные шрифты.md]]
[[Лицензия JetBrains Mono.md]]
[[Шрифт JetBrains Mono среднее.md]]
