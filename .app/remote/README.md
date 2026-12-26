# Удалённый доступ Claude

Команды запускаются в PowerShell из папки `C:\Dev\Polygram`:

| Команда | Что делает |
| --- | --- |
| `powershell -ExecutionPolicy RemoteSigned -File .app\remote\remote.ps1 on` | Включает доступ сейчас и при каждом входе в Windows |
| `powershell -ExecutionPolicy RemoteSigned -File .app\remote\remote.ps1 off` | Выключает доступ и автозапуск |
| `powershell -ExecutionPolicy RemoteSigned -File .app\remote\remote.ps1 status` | Показывает, что работает |
| `powershell -ExecutionPolicy RemoteSigned -File .app\remote\remote.ps1 obsidian` | Открывает Obsidian так, чтобы он не засыпал на заднем плане |

## Коннекторы в Claude

| Имя | Адрес | Файл с токеном |
| --- | --- | --- |
| Polygram | `https://remote.polygram.id/mcp` | `%USERPROFILE%\.polygram-remote\token-polygram.txt` |
| Obsidian | `https://obsidian.polygram.id/mcp` | `%USERPROFILE%\.polygram-remote\token-obsidian.txt` |

В заголовке запроса `Authorization` указывается `Bearer`, пробел и содержимое файла.

Почему так устроено: [ADR-009](../docs/DECISIONS/ADR-009-remote-mcp.md).
