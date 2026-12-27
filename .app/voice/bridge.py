"""Подключение локального голосового посредника к запущенному Polygram."""

import json
import os
from pathlib import Path
from urllib import error, request


class PolygramBridge:
    """Вызывает только локальный защищённый канал, не создавая вторую карту."""

    def __init__(self, connection_path=None):
        default_path = Path(__file__).resolve().parents[1] / "logs" / "mcp-connection.json"
        self.connection_path = Path(connection_path or os.environ.get("POLYGRAM_MCP_CONNECTION", default_path))
        try:
            connection = json.loads(self.connection_path.read_text(encoding="utf-8"))
        except OSError as exc:
            raise RuntimeError(f"Сначала запустите Polygram: {exc}") from exc
        self.url = f"http://{connection['host']}:{connection['port']}/rpc"
        self.token = connection["token"]

    def call(self, method, params=None):
        """Выполняет команду и возвращает её результат либо понятную ошибку."""
        # Без другой подписи команду дала Поли: по подписи история знает автора.
        params = {"agent_node": "agent-poly", **(params or {})}
        payload = json.dumps({"method": method, "params": params}, ensure_ascii=False).encode("utf-8")
        http_request = request.Request(
            self.url,
            data=payload,
            headers={
                "Authorization": f"Bearer {self.token}",
                "Content-Type": "application/json",
            },
            method="POST",
        )
        try:
            with request.urlopen(http_request, timeout=35) as response:
                body = json.load(response)
        except error.HTTPError as exc:
            try:
                detail = json.load(exc).get("error", str(exc))
            except Exception:
                detail = str(exc)
            raise RuntimeError(detail) from exc
        except (error.URLError, TimeoutError) as exc:
            raise RuntimeError(f"Polygram недоступен: {exc}") from exc
        if body.get("error"):
            raise RuntimeError(body["error"])
        return body["result"]
