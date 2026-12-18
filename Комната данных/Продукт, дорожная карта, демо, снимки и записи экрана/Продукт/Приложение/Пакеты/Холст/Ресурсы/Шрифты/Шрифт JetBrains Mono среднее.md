[[Шрифт JetBrains Mono среднее.md]]

Исходный файл: `.app/crates/canvas/assets/fonts/JetBrainsMono-Medium.ttf`.

Бинарный файл моноширинного #Шрифт JetBrains Mono, начертание Medium (500). [[Встроенные шрифты.md]] встраивает его через `include_bytes!` в `JETBRAINS_MONO_MEDIUM` и регистрирует как `jetbrains_mono_medium`.

Именованное семейство выбирает сначала Medium, затем исходные monospace fallback из стандартных `FontDefinitions`; оно не заменяет общее семейство `Monospace` для всего приложения. Встроенный тест шрифтов проверяет фактическое разрешение начертания по ширине глифа.

Условия использования и распространения находятся в [[Лицензия JetBrains Mono.md]].

Теги: #Ассет #Интерфейс #Отображение #Ресурс #Холст #Шрифт

[[Встроенные шрифты.md]]
[[Лицензия JetBrains Mono.md]]
[[Шрифт JetBrains Mono обычное.md]]
