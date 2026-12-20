//! Геометрия объектов холста по CSS-референсу «Фоновый силуэт».
//! Все размеры указаны в экранных пикселях при zoom = 1.

/// Максимум видимых показателей на сторону (лимит UI, не ядра).
pub const MAX_VISIBLE_METRICS: usize = 4;

// ========== Процесс ==========

/// Ширина карточки процесса.
pub const PROCESS_CARD_W_PX: f32 = 512.0;
/// Базовый размер названия Процесса при zoom = 1.
pub const PROCESS_TITLE_FONT_SIZE_PX: f32 = 15.0;
/// Базовый размер текста названия и значения Показателя при zoom = 1.
pub const METRIC_TEXT_FONT_SIZE_PX: f32 = 13.0;
/// Высота шапки: 12 + 15 × 1.35 + 12 + нижняя граница 1.
pub const PROCESS_HEADER_H_PX: f32 = 45.25;
/// Отступ тела сверху.
pub const PROCESS_BODY_TOP_PX: f32 = 10.0;
/// Отступ тела снизу.
pub const PROCESS_BODY_BOTTOM_PX: f32 = 12.0;
/// Отступ тела слева.
pub const PROCESS_BODY_LEFT_PX: f32 = 16.0;
/// Отступ тела справа.
pub const PROCESS_BODY_RIGHT_PX: f32 = 14.0;
/// Скругление карточки.
pub const PROCESS_BORDER_RADIUS_PX: f32 = 6.0;

// ========== Контейнер (группа показателей) ==========

/// Высота строки подписи «Запрос (N)» / «Результат (N)».
pub const GROUP_LABEL_H_PX: f32 = 13.2;
/// Дополнительный отступ подписи слева.
pub const GROUP_LABEL_LEFT_PX: f32 = 2.0;
/// Расстояние между группами Запрос и Результат.
pub const GROUP_GAP_PX: f32 = 10.0;
/// Расстояние между подписью и строками и между самими строками.
pub const ROW_GAP_PX: f32 = 4.0;
/// Скругление рамки выделенной группы.
pub const CONTAINER_BORDER_RADIUS_PX: f32 = 4.0;

// ========== Показатель ==========

/// Высота строки: 7 + max(13 × 1.2 + 4, 13px text) + 7.
pub const ROW_H_PX: f32 = 31.2;
/// Горизонтальный отступ содержимого строки.
pub const ROW_PADDING_X_PX: f32 = 10.0;
/// Скругление строки.
pub const ROW_BORDER_RADIUS_PX: f32 = 4.0;
/// Диаметр точки статуса.
pub const STATUS_DOT_SIZE_PX: f32 = 6.0;
/// Толщина внутреннего акцента строки.
pub const ROW_ACCENT_WIDTH_PX: f32 = 2.0;

// ========== Общие элементы ==========

/// Размер inline-иконки процесса.
pub const ICON_SIZE_PX: f32 = 16.0;
/// Толщина вертикального акцента объекта.
pub const OBJECT_ACCENT_WIDTH_PX: f32 = 3.0;

// ========== Отдел ==========

/// Высота шапки: 14 + 20 × 1.3 + 14 + нижняя граница 1.
pub const DEPARTMENT_HEADER_H_PX: f32 = 55.0;
/// Размер inline-иконки отдела.
pub const DEPARTMENT_ICON_SIZE_PX: f32 = 20.0;
/// Скругление отдела.
pub const DEPARTMENT_BORDER_RADIUS_PX: f32 = 8.0;
/// Отступ шапки и тела отдела слева.
pub const DEPARTMENT_LEFT_PX: f32 = 18.0;
/// Отступ шапки и тела отдела справа.
pub const DEPARTMENT_RIGHT_PX: f32 = 16.0;
/// Отступ тела отдела сверху.
pub const DEPARTMENT_BODY_TOP_PX: f32 = 14.0;
/// Отступ тела отдела снизу.
pub const DEPARTMENT_BODY_BOTTOM_PX: f32 = 16.0;
/// Расстояние между дочерними процессами.
pub const DEPARTMENT_BODY_GAP_PX: f32 = 14.0;
