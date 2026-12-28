use crate::app::PolygramApp;

pub(super) type MenuItem = (&'static str, egui_lucide::Lucide);

pub(super) fn menu_items(app: &PolygramApp) -> Vec<MenuItem> {
    let mut items = Vec::new();
    if app.right_click_metric.is_some() {
        items.push(("Изменить", egui_lucide::Lucide::Pencil));
        items.push(("Удалить", egui_lucide::Lucide::Trash));
    } else if let Some(ref object_id) = app.right_click_object {
        if let Some(obj) = app.canvas.objects.iter().find(|o| o.id == *object_id) {
            if obj.kind == polygram_core::types::NodeKind::Process {
                items.push(("Настроить иконку", egui_lucide::Lucide::Image));
                items.push(("Добавить в Запрос", egui_lucide::Lucide::Plus));
                items.push(("Добавить в Результат", egui_lucide::Lucide::Plus));
                items.push(("Переименовать", egui_lucide::Lucide::Pencil));
                items.push(("Удалить", egui_lucide::Lucide::Trash));
            } else if obj.kind == polygram_core::types::NodeKind::Department {
                items.push(("Создать Процесс в отделе", egui_lucide::Lucide::SquareEqual));
                items.push(("Создать Подотдел в Отделе", egui_lucide::Lucide::Group));
                items.push(("Настроить иконку", egui_lucide::Lucide::Image));
                items.push(("Переименовать", egui_lucide::Lucide::Pencil));
                items.push(("Удалить", egui_lucide::Lucide::Trash));
            }
        }
    } else {
        items.push(("Создать", egui_lucide::Lucide::SquarePlus));
    }
    // Общие пункты стоят внизу любого меню: и на пустом месте, и на объекте.
    items.push(("Вид", egui_lucide::Lucide::Monitor));
    items.push(("Сеанс", egui_lucide::Lucide::Power));
    items.push(("Настройки", egui_lucide::Lucide::Settings));
    items
}
