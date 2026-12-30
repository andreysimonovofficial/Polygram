"""Инструменты живой карты для Gemini Live.

Gemini не назначает технические ID. Разрушительные операции возвращают запрос
подтверждения; посредник ждёт решения пользователя и возвращает фактический исход.
"""

import asyncio
import time

from tool_list import POLY, declarations, tools_of
from tour import build_tour, describe_step, focus_params


def is_successful_creation(name, response):
    """Проверяет подтверждённое создание объекта или показателя."""
    result = response.get("result") if isinstance(response, dict) else None
    return (
        name in ("create_object", "add_metric")
        and isinstance(result, dict)
        and result.get("saved") is True
    )


def has_tool_error(response):
    """Определяет явную ошибку результата инструмента."""
    return isinstance(response, dict) and "error" in response


class SignedBridge:
    """Подписывает команды тем, кто их дал: агента приложение не выпускает из своей комнаты."""

    def __init__(self, bridge, node_id):
        self.bridge = bridge
        self.node_id = node_id

    def call(self, method, params=None):
        return self.bridge.call(method, {**(params or {}), "agent_node": self.node_id})


class GeminiToolExecutor:
    """Выполняет команды последовательно и ждёт модальные подтверждения."""

    def __init__(self, bridge, status, source_node_id=None, hop=0):
        self.source_node_id = source_node_id or POLY
        self.bridge = SignedBridge(bridge, self.source_node_id)
        self.status = status
        self.hop = int(hop or 0)
        self.tour_steps = []
        self.tour_index = 0
        # В этой реплике Поли рассказывает о шаге экскурсии и маршрут ещё не кончился.
        self.tour_speaking = False
        # Сеанс со звуком подставляет ожидание конца речи; False — человек перебил.
        self.speech_finished = None
        self.allowed = {tool["name"] for tool in tools_of(self.source_node_id)}

    async def execute(self, name, args):
        """Возвращает объект FunctionResponse с результатом либо понятной ошибкой."""
        if name not in self.allowed:
            return {"error": f"Инструмент {name} не разрешён в Live-режиме."}
        self.status.update(state="executing")
        print(f"Gemini вызывает инструмент: {name}", flush=True)
        try:
            params = dict(args or {})
            if name == "send_message":
                params["source_id"] = self.source_node_id
                params["hop"] = self.hop + 1
            if name == "get_workspace":
                params["brief"] = True
            if name == "mark_result":
                params["source_id"] = self.source_node_id
            if name == "request_secret":
                params["target_id"] = self.source_node_id
            if name in ("get_tour", "next_tour_step", "get_tour_details", "focus_object"):
                # Иначе подсветка уйдёт вперёд, пока звучит рассказ о прежнем объекте.
                if self.speech_finished is not None and not await self.speech_finished():
                    return {"result": {"interrupted": True, "message": "Пользователь перебил. Подсветка не менялась: сначала ответь ему."}}
            if name == "get_tour":
                result = await asyncio.to_thread(self._start_tour, params)
            elif name == "next_tour_step":
                result = await asyncio.to_thread(self._show_tour_step, self.tour_index + 1)
            elif name == "get_tour_details":
                result = await asyncio.to_thread(self._tour_details)
            else:
                result = await asyncio.to_thread(self.bridge.call, name, params)
            if isinstance(result, dict) and (result.get("confirmation_required") or result.get("wait")):
                return await self._wait_for_confirmation(result)
            return {"result": result}
        except Exception as exc:
            return {"error": str(exc)}

    def _start_tour(self, params):
        """Строит маршрут по живой карте и сразу показывает первый объект."""
        objects = self.bridge.call("get_workspace").get("objects", [])
        self.tour_steps = build_tour(
            objects,
            params.get("object_id"),
            params.get("direction"),
            params.get("entry_id"),
            params.get("depth") or "processes",
        )
        if not self.tour_steps:
            return {"finished": True, "message": "Здесь пока нечего показывать."}
        return self._show_tour_step(0)

    def _show_tour_step(self, index):
        """Подсветка и текст всегда об одном объекте: их выдаёт один вызов."""
        if not self.tour_steps:
            raise ValueError("Экскурсия не начата: сначала вызови get_tour.")
        # Объект могли удалить во время экскурсии: такой шаг пропускается.
        while index < len(self.tour_steps):
            self.tour_index = index
            step = self.tour_steps[index]
            try:
                self.bridge.call("focus_object", focus_params(step))
                self.tour_speaking = index + 1 < len(self.tour_steps)
            except Exception as exc:
                print(f"Шаг экскурсии пропущен: {exc}", flush=True)
                index += 1
                continue
            return {
                "highlighted": True,
                "text": step["text"],
                "step": index + 1,
                "total": len(self.tour_steps),
                "last": index + 1 == len(self.tour_steps),
            }
        self.tour_index = len(self.tour_steps)
        self.tour_speaking = False
        return {"finished": True, "message": "Маршрут закончен."}

    def _tour_details(self):
        if not self.tour_steps:
            raise ValueError("Экскурсия не начата: сначала вызови get_tour.")
        step = self.tour_steps[min(self.tour_index, len(self.tour_steps) - 1)]
        workspace = self.bridge.call("get_workspace")
        text = describe_step(workspace.get("objects", []), step, workspace.get("edges", []))
        self.bridge.call("focus_object", focus_params(step))
        self.tour_speaking = self.tour_index + 1 < len(self.tour_steps)
        return {"highlighted": True, "text": text}

    async def _wait_for_confirmation(self, request):
        """Ждёт решения в UI, не блокируя звук и обработку новых событий."""
        action_id = request["action_id"]
        self.status.update(
            state="executing",
            response=request.get(
                "message",
                "Нужно ваше подтверждение в окне Polygram. Действие пока не выполнено.",
            ),
        )
        deadline = time.monotonic() + (300.0 if request.get("wait") else 120.0)
        while time.monotonic() < deadline:
            await asyncio.sleep(0.25)
            result = await asyncio.to_thread(
                self.bridge.call, "get_action_result", {"action_id": action_id}
            )
            if result.get("status") != "pending":
                return {"result": result}
        return {
            "result": {
                "status": "pending",
                "action_id": action_id,
                "message": "Действие ещё не закончено. Не сообщай о нём как о выполненном.",
            }
        }
