use crate::{
    geometry::{EntryGeom, Geometry, ObjectGeom},
    types::{Direction, NodeKind, ObjectIx},
    values::DynamicState,
    views::MetricDefView,
};

use super::Engine;

impl Engine {
    pub fn geometry(&self) -> Geometry {
        self.hier_to_geometry()
    }

    pub fn dynamic_state(&self) -> DynamicState {
        self.vals.snapshot(self.rev)
    }

    pub fn metric_def_views(&self) -> Vec<MetricDefView> {
        self.hier
            .live_metric_defs()
            .map(|ix| {
                let md = self.hier.metric_def(ix);
                MetricDefView {
                    id: md.ext_id.clone(),
                    name: md.name.clone(),
                    kind: md.kind,
                    unit: md.unit.clone(),
                    api: md.api.clone(),
                }
            })
            .collect()
    }

    fn hier_to_geometry(&self) -> Geometry {
        // z-порядок отрисовки: объекты с большим z_order попадают в конец вектора
        // и рисуются поверх остальных. Внутренние индексы ObjectIx и параллельные
        // массивы иерархии не меняются — сортировка касается только выходного
        // Vec<ObjectGeom>.
        let mut live: Vec<ObjectIx> = self.hier.live_objects().collect();
        live.sort_by_key(|&oix| self.hier.object(oix).z_order);
        let objects: Vec<ObjectGeom> = live
            .into_iter()
            .map(|oix| {
                let o = self.hier.object(oix);
                // Собираем метрики из дочерних объектов (Container → Metric).
                let mut requests: Vec<EntryGeom> = Vec::new();
                let mut results: Vec<EntryGeom> = Vec::new();
                // Для Процесса: собираем метрики из всех вложенных Контейнеров.
                // Для Контейнера: собираем метрики из прямых дочерних объектов-метрик.
                // Для Отдела и Показателя: нет метрик.
                let metric_children: Vec<ObjectIx> = match o.kind {
                    NodeKind::Process => o
                        .children
                        .iter()
                        .filter(|&&c| self.hier.objects[c.idx()].kind == NodeKind::Container)
                        .copied()
                        .collect(),
                    NodeKind::Container => o
                        .children
                        .iter()
                        .filter(|&&c| self.hier.objects[c.idx()].kind == NodeKind::Metric)
                        .copied()
                        .collect(),
                    _ => Vec::new(),
                };
                for &cix in &metric_children {
                    let c = self.hier.object(cix);
                    if c.kind == NodeKind::Container {
                        // Рекурсивно собираем метрики из контейнера.
                        for &mc in &c.children {
                            if self.hier.objects[mc.idx()].kind == NodeKind::Metric {
                                if let Some(e) = self.hier.objects[mc.idx()].entry_ix {
                                    if self.hier.object_metric(e).alive {
                                        let meta = self.hier.object_metric(e);
                                        let md = self.hier.metric_def(meta.metric_def);
                                        let geom = EntryGeom {
                                            ix: e.0,
                                            name: meta.ext_id.clone(),
                                            title: self.hier.objects[mc.idx()].name.clone(),
                                            value: self.vals.value[e.idx()].clone(),
                                            supplied: self.vals.supplied[e.idx()].clone(),
                                            unit: md.unit.clone(),
                                            description: meta.description.clone(),
                                        };
                                        match meta.direction {
                                            Direction::Request => requests.push(geom),
                                            Direction::Result => results.push(geom),
                                        }
                                    }
                                }
                            }
                        }
                    } else if c.kind == NodeKind::Metric {
                        // Прямая метрика (обратная совместимость).
                        if let Some(e) = c.entry_ix {
                            if self.hier.object_metric(e).alive {
                                let meta = self.hier.object_metric(e);
                                let md = self.hier.metric_def(meta.metric_def);
                                let geom = EntryGeom {
                                    ix: e.0,
                                    name: meta.ext_id.clone(),
                                    title: self.hier.objects[c.ix.idx()].name.clone(),
                                    value: self.vals.value[e.idx()].clone(),
                                    supplied: self.vals.supplied[e.idx()].clone(),
                                    unit: md.unit.clone(),
                                    description: meta.description.clone(),
                                };
                                match meta.direction {
                                    Direction::Request => requests.push(geom),
                                    Direction::Result => results.push(geom),
                                }
                            }
                        }
                    }
                }
                // Также включаем прямые записи (обратная совместимость с Process/Department).
                for &e in &o.requests {
                    if self.hier.object_metric(e).alive {
                        let meta = self.hier.object_metric(e);
                        let md = self.hier.metric_def(meta.metric_def);
                        requests.push(EntryGeom {
                            ix: e.0,
                            name: meta.ext_id.clone(),
                            title: md.name.clone(),
                            value: self.vals.value[e.idx()].clone(),
                            supplied: self.vals.supplied[e.idx()].clone(),
                            unit: md.unit.clone(),
                            description: meta.description.clone(),
                        });
                    }
                }
                for &e in &o.results {
                    if self.hier.object_metric(e).alive {
                        let meta = self.hier.object_metric(e);
                        let md = self.hier.metric_def(meta.metric_def);
                        results.push(EntryGeom {
                            ix: e.0,
                            name: meta.ext_id.clone(),
                            title: md.name.clone(),
                            value: self.vals.value[e.idx()].clone(),
                            supplied: self.vals.supplied[e.idx()].clone(),
                            unit: md.unit.clone(),
                            description: meta.description.clone(),
                        });
                    }
                }
                let rect = self.layout.rect_of(oix);
                ObjectGeom {
                    ix: oix.0,
                    id: o.id.clone(),
                    name: o.name.clone(),
                    kind: o.kind,
                    rect,
                    direction: o.direction,
                    requests,
                    results,
                    parent: o.parent.map(|p| self.hier.object(p).id.clone()),
                    icon: o.icon.clone(),
                    description: o.description.clone(),
                }
            })
            .collect();
        let edges: Vec<crate::geometry::EdgeGeom> = self
            .hier
            .live_edges()
            .map(|eix| {
                let e = self.hier.edge(eix);
                crate::geometry::EdgeGeom {
                    ix: eix.0,
                    from: e.from.0,
                    to: e.to.0,
                }
            })
            .collect();
        Geometry {
            rev: self.geo_rev,
            objects,
            edges,
        }
    }
}
