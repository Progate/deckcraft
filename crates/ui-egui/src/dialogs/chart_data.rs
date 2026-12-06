use std::sync::{Arc, Mutex};

use craft::i18n::Word;
use craft::table::ui::grid::{CellAt, CellGrid, GridModel, GridState, LineIndex};
use craft::ui::buttons::Button;
use craft::ui::contract::{Bind, PaintUi, Props as _, Show as _, ShowContainer as _, clicked};
use craft::ui::dialog::DialogHost;
use craft::ui::layout_components::{Row, Stack};
use craft::ui::patterns::form_dialogs::{DialogFields, FieldValue, HostedParamDialog, Param, ParamDialog, ParamKind, ParamLayout, ParamResult};
use craft::ui::primitives::TextRun;
use craft::ui::runtime::env::Env;
use craft::ui::style::TypeRole;
use serde_json::{Value, json};

/// Where each column (series) or row (category) came from (`None` for one added here), so
/// deleting one keeps the others' colours (`chart.data`'s `from` and `categoryFrom`).
fn origins(fields: &DialogFields, key: &str) -> Vec<Option<usize>> {
    fields.get(key).and_then(|value| serde_json::to_value(value).ok()).and_then(|value| serde_json::from_value(value).ok()).unwrap_or_default()
}

fn grid_value(fields: &DialogFields) -> Result<Vec<Vec<String>>, String> {
    fields
        .get("grid")
        .and_then(|value| serde_json::to_value(value).ok())
        .and_then(|value| serde_json::from_value(value).ok())
        .ok_or_else(|| "Chart data must be rows of text cells".to_owned())
}

/// Height of the Chart Data sheet; it scrolls past this.
const CHART_DATA_HEIGHT: f32 = 240.0;

struct ChartGrid {
    cells: Vec<Vec<String>>,
    rows: LineIndex,
    columns: LineIndex,
    pad: f32,
}

impl ChartGrid {
    fn new(cells: Vec<Vec<String>>, env: &Env) -> Self {
        let rows = cells.len() as u32;
        let columns = cells.iter().map(Vec::len).max().unwrap_or_default() as u32;
        Self {
            cells,
            rows: LineIndex::uniform(env.tokens.typography.body.line_height, rows),
            columns: LineIndex::uniform(env.tokens.size.length.number.sm, columns),
            pad: env.tokens.space.gap.inline,
        }
    }
}

impl GridModel for ChartGrid {
    fn rows(&self) -> &LineIndex {
        &self.rows
    }

    fn columns(&self) -> &LineIndex {
        &self.columns
    }

    fn last_used(&self) -> CellAt<u32> {
        CellAt::new(self.rows.count().saturating_sub(1), self.columns.count().saturating_sub(1))
    }

    fn paint_cell(&self, ui: &mut PaintUi<'_>, rect: egui::Rect, cell: CellAt<u32>, zoom: f32) {
        let text = self.cell_text(cell);
        let inner = rect.shrink2(egui::vec2(self.pad * zoom, 0.0));
        ui.draw().text(inner, &TextRun::new(text.as_str()).role(TypeRole::Body).elide());
    }

    fn cell_text(&self, cell: CellAt<u32>) -> String {
        self.cells.get(cell.row as usize).and_then(|row| row.get(cell.column as usize)).cloned().unwrap_or_default()
    }
}

/// Opens the selected chart's categories and series as an editable sheet.
pub(crate) fn open(app: &crate::SlideApp, ctx: &egui::Context, _params: &Value) -> HostedParamDialog {
    let selected = app.session.active().and_then(|doc| {
        doc.selected_shapes().into_iter().find_map(|shape| match &shape.kind {
            deckcraft_model::ShapeKind::Chart(chart) => Some((chart.as_ref(), shape.id)),
            _ => None,
        })
    });
    let Some((chart, id)) = selected else {
        return HostedParamDialog::new(ctx, "chartData", DialogFields::new(), |fields| {
            let note = Param::read_only_text("note", "", Word::plain(tl!("Select a chart first."))).full_width();
            ParamDialog::new("chartData", Word::plain(tl!("Chart Data")), vec![note])
                .values(Bind::bound(fields))
                .layout(ParamLayout::Document)
                .caption_column(true)
                .close_unchanged(true)
        });
    };
    let mut cells: Vec<Vec<String>> = vec![std::iter::once(String::new()).chain(chart.series.iter().map(|series| series.name.clone())).collect()];
    for (at, category) in chart.categories.iter().enumerate() {
        let values = chart.series.iter().map(|series| series.values.get(at).copied().flatten().map(|value| value.to_string()).unwrap_or_default());
        cells.push(std::iter::once(category.clone()).chain(values).collect());
    }
    let cols: Vec<Option<usize>> = (0..chart.series.len()).map(Some).collect();
    let rows: Vec<Option<usize>> = (0..chart.categories.len()).map(Some).collect();
    let fields = DialogFields::from_pairs([
        ("id", FieldValue::Int(i64::from(id.0))),
        ("grid", FieldValue::Json(json!(cells))),
        ("cols", FieldValue::Json(json!(cols))),
        ("rows", FieldValue::Json(json!(rows))),
    ]);
    let state = Arc::new(Mutex::new(GridState::default()));
    let grid = Param::custom("grid", Word::plain("Chart data"), move |ui, fields, custom| {
        Stack::new()
            .show(ui, |ui, _| {
                let Ok(cells) = grid_value(fields) else {
                    custom.unparsed(true);
                    return;
                };
                let mut model = ChartGrid::new(cells, &Env::of(ui));
                let (mut cols, mut rows) = (origins(fields, "cols"), origins(fields, "rows"));
                let mut changed = false;
                let mut state = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                // A sheet of fixed height that scrolls its own rows: growing with each row moved the
                // dialog's OK and Cancel down under the pointer every time + Row was pressed.
                let out = egui::ScrollArea::both()
                    .id_salt("chart-data-sheet")
                    .auto_shrink([true, false])
                    .max_height(CHART_DATA_HEIGHT)
                    .show(ui, |ui| CellGrid::new(Word::plain("Chart data"), &model, &mut state).headings(false).natural_height(true).show_sheet(ui))
                    .inner;
                if let Some(edit) = out.committed
                    && let Some(cell) = model.cells.get_mut(edit.cell.row as usize).and_then(|row| row.get_mut(edit.cell.column as usize))
                {
                    changed |= *cell != edit.text;
                    *cell = edit.text;
                }
                Row::new().show(ui, |ui, _| {
                    if clicked(&Button::new(Word::plain(tl!("+ Row"))).show(ui)) {
                        model.cells.push(vec![String::new(); model.columns.count() as usize]);
                        rows.push(None);
                        changed = true;
                    }
                    if clicked(&Button::new(Word::plain(tl!("+ Series"))).show(ui)) {
                        changed |= !model.cells.is_empty();
                        for row in &mut model.cells {
                            row.push(String::new());
                        }
                        cols.push(None);
                    }
                    // Delete the series (column) or category (row) of the selected cell; a chart
                    // keeps at least one of each.
                    let active = state.selection.active().copied();
                    let column = active.map(|cell| cell.column as usize).filter(|c| *c >= 1);
                    let series_count = model.cells.first().map_or(0, |r| r.len().saturating_sub(1));
                    if clicked(&Button::new(Word::plain(tl!("Delete Series"))).enabled(column.is_some() && series_count > 1).show(ui))
                        && let Some(c) = column
                    {
                        for row in &mut model.cells {
                            if c < row.len() {
                                row.remove(c);
                            }
                        }
                        if c - 1 < cols.len() {
                            cols.remove(c - 1);
                        }
                        changed = true;
                    }
                    let row = active.map(|cell| cell.row as usize).filter(|r| *r >= 1 && *r < model.cells.len());
                    if clicked(&Button::new(Word::plain(tl!("Delete Category"))).enabled(row.is_some() && model.cells.len() > 2).show(ui))
                        && let Some(r) = row
                    {
                        model.cells.remove(r);
                        if r - 1 < rows.len() {
                            rows.remove(r - 1);
                        }
                        changed = true;
                    }
                });
                if changed {
                    fields.set("grid", FieldValue::Json(json!(model.cells)));
                    fields.set("cols", FieldValue::Json(json!(cols)));
                    fields.set("rows", FieldValue::Json(json!(rows)));
                }
            })
            .output
    })
    .full_width();
    // The rows are built on each pass, so their translated labels follow a language switch.
    HostedParamDialog::new(ctx, "chartData", fields, move |fields| {
        let rows = vec![
            Param::new("id", "", ParamKind::int(None, None, i64::from(id.0))).shown(false),
            Param::custom("cols", "", |ui, _, _| ui.allocate_response(egui::Vec2::ZERO, egui::Sense::hover())).shown(false).not_remembered(),
            Param::custom("rows", "", |ui, _, _| ui.allocate_response(egui::Vec2::ZERO, egui::Sense::hover())).shown(false).not_remembered(),
            Param::read_only_text("hint", "", Word::plain(tl!("Edit the data: first row = series names, first column = categories."))).full_width(),
            grid.clone(),
        ];
        ParamDialog::new("chartData", Word::plain(tl!("Chart Data")), rows)
            .values(Bind::bound(fields))
            .layout(ParamLayout::Document)
            .caption_column(true)
    })
}

/// Applies the confirmed sheet to its chart, returning any command refusal to the held form.
pub(crate) fn finish(app: &mut crate::SlideApp, result: &ParamResult, _host: &mut DialogHost) -> Result<(), String> {
    let Some(id) = result.fields.int("id") else { return Ok(()) };
    let cells = grid_value(&result.fields)?;
    let (cols, rows) = (origins(&result.fields, "cols"), origins(&result.fields, "rows"));
    let categories: Vec<_> = cells.iter().skip(1).map(|row| row.first().cloned().unwrap_or_default()).collect();
    let series: Vec<_> = cells
        .first()
        .into_iter()
        .flatten()
        .skip(1)
        .enumerate()
        .map(|(at, name)| {
            let values: Vec<_> = cells.iter().skip(1).map(|row| row.get(at + 1).and_then(|cell| cell.trim().parse::<f64>().ok())).collect();
            json!({"name": name, "values": values, "from": cols.get(at).copied().flatten()})
        })
        .collect();
    let mut params = json!({"id": id, "categories": categories, "series": series});
    // Only when the rows still line up with the categories they came from.
    if rows.len() == categories.len() {
        params["categoryFrom"] = json!(rows);
    }
    app.run("chart.data", params).map(|_| ())
}

#[cfg(test)]
mod tests {
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable as _;
    use serde_json::json;

    use crate::{Services, SlideApp};

    /// QA: adding rows in the Chart Data dialog keeps OK where it was (it moved down each time).
    #[test]
    fn ok_stays_put_as_rows_are_added() {
        let mut session = deckcraft_engine::Session::with_new();
        session.execute("slide.new", &json!({"layout": "blank"})).unwrap();
        session.execute("insert.chart", &json!({})).unwrap();
        let mut h = crate::test_harness::harness_with(
            session,
            Services::default(),
            Harness::<SlideApp>::builder().with_size(egui::vec2(1440.0, 900.0)).with_step_dt(1.0 / 60.0),
            |_| {},
        );
        h.run_steps(2);
        h.state_mut().open_dialog("chartData", json!({}));
        h.run_steps(3);
        let first = h.get_by_label("OK").rect();
        for _ in 0..6 {
            h.get_by_label("+ Row").click();
            h.run_steps(3);
            let now = h.get_by_label("OK").rect();
            assert!((now.min.y - first.min.y).abs() < 1.0, "OK moved from {first:?} to {now:?}");
        }
        h.get_by_label("OK").click();
        h.run_steps(3);
        assert!(!crate::dialogs::modal_open(&h.ctx));
    }
}
