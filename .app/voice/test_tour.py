"""Проверки детерминированного маршрута экскурсии без сети и аудио."""

import unittest

from tour import build_tour, describe_step, focus_params


def sample_objects():
    return [
        {
            "id": "001",
            "name": "Маркетинг",
            "kind": "department",
            "parent_id": None,
            "requests": [],
            "results": [],
        },
        {
            "id": "002",
            "name": "Таргетированная реклама",
            "kind": "process",
            "parent_id": "001",
            "requests": [],
            "results": [
                {
                    "id": "views",
                    "name": "Просмотры",
                    "kind": "Number",
                    "unit": "просмотров",
                    "value": {"Number": 1200.0},
                    "required": "Null",
                    "status_text": "Поступает",
                    "connected": True,
                }
            ],
        },
    ]


class TourTests(unittest.TestCase):
    def test_full_route_uses_real_hierarchy_values_and_focus_ids(self):
        steps = build_tour(sample_objects())
        self.assertEqual(
            [step["kind"] for step in steps],
            ["object", "object", "container", "metric"],
        )
        self.assertEqual(steps[0]["text"], "Отдел Маркетинг. Процессы: Таргетированная реклама.")
        self.assertIn("Таргетированная реклама", steps[1]["text"])
        self.assertEqual(steps[2]["text"], "Результат. Показателей: 1.")
        self.assertEqual(steps[3]["text"], "Просмотры: 1200 просмотров.")
        self.assertEqual(
            focus_params(steps[3]),
            {"object_id": "002", "direction": "result", "entry_id": "views"},
        )

    def test_specific_metric_is_a_single_step_and_supports_detail(self):
        steps = build_tour(sample_objects(), "002", "result", "views")
        self.assertEqual(len(steps), 1)
        detail = describe_step(sample_objects(), steps[0])
        self.assertIn("Поступает", detail)
        self.assertIn("есть связи", detail)

    def test_overview_covers_every_nested_department_with_its_content(self):
        objects = sample_objects() + [
            {"id": "010", "name": "PR", "kind": "department", "parent_id": "001",
             "description": "Отвечает за публикации. Второе предложение."},
            {"id": "011", "name": "Интервью", "kind": "process", "parent_id": "010"},
        ]
        steps = build_tour(objects, "001", depth="overview")
        self.assertEqual([step["object_id"] for step in steps], ["001", "010"])
        self.assertIn("Отделы внутри: PR.", steps[0]["text"])
        self.assertEqual(
            steps[1]["text"], "Отдел PR. Отвечает за публикации. Процессы: Интервью."
        )
        # Без вложенных отделов обзор показывает процессы, а не один шаг.
        self.assertEqual(len(build_tour(sample_objects(), "001", depth="overview")), 2)

    def test_processes_depth_names_results_and_skips_metric_steps(self):
        steps = build_tour(sample_objects(), depth="processes")
        self.assertEqual([step["kind"] for step in steps], ["object", "object"])
        self.assertIn("Результат: Просмотры — 1200 просмотров.", steps[1]["text"])

    def test_details_name_links_with_other_objects(self):
        objects = sample_objects() + [
            {"id": "003", "name": "Продажи", "kind": "process", "parent_id": None,
             "requests": [{"id": "views", "name": "Просмотры"}], "results": []},
        ]
        edges = [{"from_object": "002", "from_entry": "views",
                  "to_object": "003", "to_entry": "views"}]
        step = {"object_id": "002"}
        self.assertIn("Передаёт: Просмотры в процесс Продажи.", describe_step(objects, step, edges))
        self.assertIn(
            "Передаёт: Просмотры в процесс Продажи.",
            describe_step(objects, {"object_id": "001"}, edges),
        )
        self.assertIn(
            "Получает: Просмотры от процесса Таргетированная реклама.",
            describe_step(objects, {"object_id": "003"}, edges),
        )

    def test_empty_containers_are_not_narrated(self):
        steps = build_tour(sample_objects(), "002")
        self.assertNotIn("Запрос.", [step["text"] for step in steps])
        self.assertEqual(len(steps), 3)

    def test_missing_target_returns_honest_error(self):
        with self.assertRaisesRegex(ValueError, "не найден"):
            build_tour(sample_objects(), "missing")


if __name__ == "__main__":
    unittest.main()
