//! Small layout choices the user makes with the mouse (UI zoom, where the chain / settings
//! divider sits, folded side panels), remembered between runs.
//!
//! Widgets read and write them through the egui context ([`get`] / [`update`]), so they need no
//! access to the shell; [`crate::CoreShell`] loads the file at start-up, applies the zoom, and
//! writes the file back only when something changed.

use eframe::egui;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

use crate::store;

/// Smallest and largest UI zoom offered (Ctrl - / Ctrl + step by 10 %).
pub const MIN_ZOOM: f32 = 0.6;
pub const MAX_ZOOM: f32 = 2.0;

/// Grid dimensions for Stage View's free 2D canvas layout (supports 0.5-step increments).
pub const STAGE_CANVAS_COLS: u8 = 12;
pub const STAGE_CANVAS_MAX_ROW: u8 = 40;
pub const STAGE_CANVAS_MAX_ROWS: u8 = 8;
pub const STAGE_CANVAS_STEP: f32 = 0.5;
pub const STAGE_CANVAS_MIN_SPAN: f32 = 0.5;

/// Snaps a grid coordinate or span to the nearest 0.5-step increment.
pub fn snap_stage_half(v: f32) -> f32 {
    if v.is_finite() {
        (v * 2.0).round() * 0.5
    } else {
        0.0
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiPrefs {
    /// UI zoom on top of the OS display scaling (1.0 = as Windows / macOS scale it).
    pub zoom: f32,
    /// Height of the signal-flow area as a share of the rig body, per screen id; absent = automatic.
    pub flow_split: BTreeMap<String, f32>,
    /// Side panels the user folded away, by panel id.
    pub folded_panels: BTreeMap<String, bool>,
    /// Signal flows that show only the blocks that are on ("Active Only"), by screen id.
    pub flow_active_only: BTreeMap<String, bool>,
    /// What the EQ panel shows live behind its curve and faders.
    pub eq_spectrum: crate::views::eq_spectrum::SpectrumShow,
    /// Whether Stage View opens in full screen (true) or a resizable window (false).
    #[serde(default = "default_true")]
    pub stage_fullscreen: bool,
    /// Ordered list of Stage View panel keys chosen by the user; empty = default order.
    #[serde(default)]
    pub stage_panel_order: Vec<String>,
    /// Relative flex weights of Stage View panels keyed by panel id; absent = default weight.
    #[serde(default, deserialize_with = "de_f32_map")]
    pub stage_panel_weights: BTreeMap<String, f32>,
    /// Per-section customized control lists and weights for Stage View; absent key = defaults.
    #[serde(default)]
    pub stage_section_items: BTreeMap<String, Vec<StageItemPref>>,
    /// Free 2D canvas layout items for Stage View (`None` = built-in default canvas).
    #[serde(default)]
    pub stage_canvas: Option<Vec<StageCanvasItem>>,
    /// Saved named Stage View layout presets keyed by preset name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub stage_layout_presets: BTreeMap<String, Vec<StageCanvasItem>>,
    /// Name of the active Stage View layout preset (built-in or user-saved), if chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage_active_layout: Option<String>,
    /// Built-in Stage View layout preset names deleted/hidden by the user.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stage_hidden_builtins: Vec<String>,
    /// Pause continuous live SysEx meters/spectrum for DAW compatibility while keeping editing active.
    #[serde(default)]
    pub live_meters_paused: bool,
    /// Display die temperature in Fahrenheit (false = Celsius).
    #[serde(default)]
    pub temp_unit_f: bool,
    /// Show live peak level meters on Stage View block tiles and Stage Signal Flow.
    #[serde(default = "default_true")]
    pub stage_block_meters: bool,
}

fn de_f32_map<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<BTreeMap<String, f32>, D::Error> {
    let raw = BTreeMap::<String, Option<f32>>::deserialize(deserializer)?;
    Ok(raw.into_iter().filter_map(|(k, v)| v.map(|f| (k, f))).collect())
}

fn de_weight<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<f32, D::Error> {
    Ok(Option::<f32>::deserialize(deserializer)?.unwrap_or(1.0))
}

/// One control entry inside a Stage View section (preset order + relative grid weight).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StageItemPref {
    pub id: String,
    #[serde(default = "default_one", deserialize_with = "de_weight")]
    pub weight: f32,
}

/// Fader orientation mode for a Stage View slider tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StageSliderStyle {
    #[default]
    Auto,
    Horizontal,
    Vertical,
}

/// Allowed range for manual per-tile content size multiplier in Stage View.
pub const STAGE_CONTENT_SCALE_MIN: f32 = 0.5;
pub const STAGE_CONTENT_SCALE_MAX: f32 = 2.5;

/// One placed and sized item (or combined control group) on Stage View's 12-column open canvas.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StageCanvasItem {
    pub id: String,
    #[serde(default)]
    pub col: f32,
    #[serde(default)]
    pub row: f32,
    #[serde(default = "default_canvas_cols")]
    pub cols: f32,
    #[serde(default = "default_canvas_rows")]
    pub rows: f32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default)]
    pub slider_style: StageSliderStyle,
    #[serde(default = "default_true")]
    pub show_label: bool,
    #[serde(default = "default_true")]
    pub show_value: bool,
    #[serde(default = "default_true")]
    pub fill_tile: bool,
    /// Manual per-tile content size multiplier (`1.0` = automatic/default).
    #[serde(default = "default_one")]
    pub content_scale: f32,
}

impl StageCanvasItem {
    pub fn new(id: impl Into<String>, col: f32, row: f32, cols: f32, rows: f32) -> Self {
        Self {
            id: id.into(),
            col,
            row,
            cols,
            rows,
            members: Vec::new(),
            title: None,
            slider_style: StageSliderStyle::Auto,
            show_label: true,
            show_value: true,
            fill_tile: true,
            content_scale: 1.0,
        }
    }

    pub fn sanitize(mut self) -> Option<Self> {
        if self.id.trim().is_empty() {
            return None;
        }
        self.cols = snap_stage_half(if self.cols.is_finite() { self.cols } else { 4.0 })
            .clamp(STAGE_CANVAS_MIN_SPAN, STAGE_CANVAS_COLS as f32);
        self.col = snap_stage_half(if self.col.is_finite() { self.col } else { 0.0 })
            .clamp(0.0, STAGE_CANVAS_COLS as f32 - self.cols);
        self.rows = snap_stage_half(if self.rows.is_finite() { self.rows } else { 1.0 })
            .clamp(STAGE_CANVAS_MIN_SPAN, STAGE_CANVAS_MAX_ROWS as f32);
        self.row = snap_stage_half(if self.row.is_finite() { self.row } else { 0.0 })
            .clamp(0.0, STAGE_CANVAS_MAX_ROW as f32);
        self.members.retain(|m| !m.trim().is_empty());
        self.title = self
            .title
            .map(|t| t.trim().to_owned())
            .filter(|t| !t.is_empty());
        self.content_scale = if self.content_scale.is_finite() {
            self.content_scale
                .clamp(STAGE_CONTENT_SCALE_MIN, STAGE_CONTENT_SCALE_MAX)
        } else {
            1.0
        };
        Some(self)
    }
}

fn default_canvas_cols() -> f32 {
    4.0
}

fn default_canvas_rows() -> f32 {
    1.0
}

fn default_one() -> f32 {
    1.0
}

fn default_true() -> bool {
    true
}

impl Default for UiPrefs {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            flow_split: BTreeMap::new(),
            folded_panels: BTreeMap::new(),
            flow_active_only: BTreeMap::new(),
            eq_spectrum: Default::default(),
            stage_fullscreen: true,
            stage_panel_order: Vec::new(),
            stage_panel_weights: BTreeMap::new(),
            stage_section_items: BTreeMap::new(),
            stage_canvas: None,
            stage_layout_presets: BTreeMap::new(),
            stage_active_layout: None,
            stage_hidden_builtins: Vec::new(),
            live_meters_paused: false,
            temp_unit_f: false,
            stage_block_meters: true,
        }
    }
}

impl UiPrefs {
    pub fn load(path: &Path) -> Self {
        let mut p: UiPrefs = store::read_text(path)
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        p.zoom = clamp_zoom(p.zoom);
        p.flow_split
            .retain(|_, f| f.is_finite() && (0.05..=0.95).contains(f));
        p.stage_panel_weights
            .retain(|_, w| w.is_finite() && (0.25..=6.0).contains(w));
        p.stage_section_items.retain(|k, _| !k.trim().is_empty());
        for items in p.stage_section_items.values_mut() {
            items.retain(|it| !it.id.trim().is_empty());
            for it in items {
                it.weight = if it.weight.is_finite() {
                    it.weight.clamp(0.6, 3.0)
                } else {
                    1.0
                };
            }
        }
        if let Some(canvas) = p.stage_canvas.take() {
            p.stage_canvas = Some(
                canvas
                    .into_iter()
                    .filter_map(StageCanvasItem::sanitize)
                    .collect(),
            );
        }
        let old_presets = std::mem::take(&mut p.stage_layout_presets);
        for (name, items) in old_presets {
            let trimmed = name.trim().to_owned();
            if trimmed.is_empty() {
                continue;
            }
            p.stage_layout_presets.insert(
                trimmed,
                items.into_iter().filter_map(StageCanvasItem::sanitize).collect(),
            );
        }
        p.stage_active_layout = p
            .stage_active_layout
            .take()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let mut seen_hidden = Vec::new();
        for name in std::mem::take(&mut p.stage_hidden_builtins) {
            let trimmed = name.trim().to_owned();
            if !trimmed.is_empty() && !seen_hidden.contains(&trimmed) {
                seen_hidden.push(trimmed);
            }
        }
        p.stage_hidden_builtins = seen_hidden;
        p
    }

    pub fn save(&self, path: &Path) {
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = store::write_atomic(path, json.as_bytes());
        }
    }
}

pub fn clamp_zoom(z: f32) -> f32 {
    if z.is_finite() {
        z.clamp(MIN_ZOOM, MAX_ZOOM)
    } else {
        1.0
    }
}

fn id() -> egui::Id {
    egui::Id::new("openrig_ui_prefs")
}

/// The current preferences (defaults until the shell has loaded them).
pub fn get(ctx: &egui::Context) -> UiPrefs {
    ctx.data(|d| d.get_temp::<UiPrefs>(id()))
        .unwrap_or_default()
}

/// Changes the preferences; the shell saves them on its next frame.
pub fn update<R>(ctx: &egui::Context, f: impl FnOnce(&mut UiPrefs) -> R) -> R {
    ctx.data_mut(|d| f(d.get_temp_mut_or_default::<UiPrefs>(id())))
}

pub(crate) fn install(ctx: &egui::Context, prefs: UiPrefs) {
    ctx.set_zoom_factor(prefs.zoom);
    ctx.data_mut(|d| d.insert_temp(id(), prefs));
}

/// Sets the UI zoom (clamped) and remembers it.
pub fn set_zoom(ctx: &egui::Context, zoom: f32) {
    let z = (clamp_zoom(zoom) * 10.0).round() / 10.0;
    ctx.set_zoom_factor(z);
    update(ctx, |p| p.zoom = z);
}

pub fn panel_folded(ctx: &egui::Context, panel: &str) -> bool {
    get(ctx).folded_panels.get(panel).copied().unwrap_or(false)
}

pub fn set_panel_folded(ctx: &egui::Context, panel: &str, folded: bool) {
    update(ctx, |p| {
        if folded {
            p.folded_panels.insert(panel.to_string(), true);
        } else {
            p.folded_panels.remove(panel);
        }
    });
}

/// Returns whether a panel is visible, falling back to `default_visible` when unset.
pub fn panel_visible_with_default(
    ctx: &egui::Context,
    panel: &str,
    default_visible: bool,
) -> bool {
    !get(ctx)
        .folded_panels
        .get(panel)
        .copied()
        .unwrap_or(!default_visible)
}

/// Persists panel visibility, storing only deviations from `default_visible`.
pub fn set_panel_visible(
    ctx: &egui::Context,
    panel: &str,
    visible: bool,
    default_visible: bool,
) {
    let folded = !visible;
    update(ctx, |p| {
        if folded == !default_visible {
            p.folded_panels.remove(panel);
        } else {
            p.folded_panels.insert(panel.to_string(), folded);
        }
    });
}

/// True when the signal flow of screen `flow` shows only the blocks that are on.
pub fn flow_active_only(ctx: &egui::Context, flow: &str) -> bool {
    get(ctx)
        .flow_active_only
        .get(flow)
        .copied()
        .unwrap_or(false)
}

pub fn set_flow_active_only(ctx: &egui::Context, flow: &str, on: bool) {
    update(ctx, |p| {
        if on {
            p.flow_active_only.insert(flow.to_string(), true);
        } else {
            p.flow_active_only.remove(flow);
        }
    });
}

/// True when Stage View should open full screen rather than in a resizable window.
pub fn stage_fullscreen(ctx: &egui::Context) -> bool {
    get(ctx).stage_fullscreen
}

/// Remembers whether Stage View should open full screen or windowed.
pub fn set_stage_fullscreen(ctx: &egui::Context, fullscreen: bool) {
    update(ctx, |p| p.stage_fullscreen = fullscreen);
}

/// Returns the user's saved Stage View panel order (empty = default order).
pub fn stage_panel_order(ctx: &egui::Context) -> Vec<String> {
    get(ctx).stage_panel_order
}

/// Persists the ordered list of Stage View panel keys.
pub fn set_stage_panel_order(ctx: &egui::Context, order: Vec<String>) {
    update(ctx, |p| p.stage_panel_order = order);
}

/// Returns saved relative flex weights per Stage View panel key.
pub fn stage_panel_weights(ctx: &egui::Context) -> BTreeMap<String, f32> {
    get(ctx).stage_panel_weights
}

/// Persists a relative flex weight for one Stage View panel key (`0.25..=6.0`).
pub fn set_stage_panel_weight(ctx: &egui::Context, panel: &str, weight: f32) {
    if !weight.is_finite() {
        return;
    }
    let w = weight.clamp(0.25, 6.0);
    update(ctx, |p| {
        p.stage_panel_weights.insert(panel.to_string(), w);
    });
}

/// Returns saved per-section Stage View controls (`None` = use default controls for that section).
pub fn stage_section_items(ctx: &egui::Context, panel: &str) -> Option<Vec<StageItemPref>> {
    get(ctx).stage_section_items.get(panel).cloned()
}

/// Persists per-section Stage View controls (`None` restores defaults for that section).
pub fn set_stage_section_items(
    ctx: &egui::Context,
    panel: &str,
    items: Option<Vec<StageItemPref>>,
) {
    update(ctx, |p| {
        if let Some(mut list) = items {
            list.retain(|it| !it.id.trim().is_empty());
            for it in &mut list {
                it.weight = if it.weight.is_finite() {
                    it.weight.clamp(0.6, 3.0)
                } else {
                    1.0
                };
            }
            p.stage_section_items.insert(panel.to_string(), list);
        } else {
            p.stage_section_items.remove(panel);
        }
    });
}

/// Returns the saved free 2D canvas items for Stage View (`None` = use built-in default layout).
pub fn stage_canvas(ctx: &egui::Context) -> Option<Vec<StageCanvasItem>> {
    get(ctx).stage_canvas
}

/// Persists free 2D canvas items for Stage View (`None` restores built-in default layout).
pub fn set_stage_canvas(ctx: &egui::Context, items: Option<Vec<StageCanvasItem>>) {
    update(ctx, |p| {
        p.stage_canvas = items.map(|list| {
            list.into_iter()
                .filter_map(StageCanvasItem::sanitize)
                .collect()
        });
    });
}

/// Returns all user-saved Stage View layout presets keyed by name.
pub fn stage_layout_presets(ctx: &egui::Context) -> BTreeMap<String, Vec<StageCanvasItem>> {
    get(ctx).stage_layout_presets
}

/// Returns the active Stage View layout preset name, if one is selected.
pub fn stage_active_layout(ctx: &egui::Context) -> Option<String> {
    get(ctx).stage_active_layout
}

/// Sets the active Stage View layout preset name.
pub fn set_stage_active_layout(ctx: &egui::Context, name: Option<String>) {
    update(ctx, |p| {
        p.stage_active_layout = name
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
    });
}

/// Saves (or overwrites) a named Stage View layout preset and sets it active.
pub fn save_stage_layout_preset(ctx: &egui::Context, name: String, items: Vec<StageCanvasItem>) {
    let trimmed = name.trim().to_owned();
    if trimmed.is_empty() {
        return;
    }
    let clean: Vec<StageCanvasItem> = items
        .into_iter()
        .filter_map(StageCanvasItem::sanitize)
        .collect();
    update(ctx, |p| {
        p.stage_layout_presets.insert(trimmed.clone(), clean.clone());
        p.stage_canvas = Some(clean);
        p.stage_active_layout = Some(trimmed);
    });
}

/// Renames a saved or built-in Stage View layout preset while keeping current active edits intact.
/// Returns `false` if `new_name` trims empty or equals `old_name`.
pub fn rename_stage_layout_preset(
    ctx: &egui::Context,
    old_name: &str,
    new_name: &str,
    fallback_items: Vec<StageCanvasItem>,
    old_is_builtin: bool,
    was_active: bool,
) -> bool {
    update(ctx, |p| {
        let trimmed = new_name.trim().to_owned();
        if trimmed.is_empty() || trimmed == old_name {
            return false;
        }
        let items = p.stage_layout_presets.remove(old_name).unwrap_or_else(|| {
            fallback_items
                .into_iter()
                .filter_map(StageCanvasItem::sanitize)
                .collect()
        });
        if old_is_builtin && !p.stage_hidden_builtins.iter().any(|n| n == old_name) {
            p.stage_hidden_builtins.push(old_name.to_owned());
        }
        p.stage_hidden_builtins.retain(|n| n != &trimmed);
        p.stage_layout_presets.insert(trimmed.clone(), items);
        if was_active {
            p.stage_active_layout = Some(trimmed);
        }
        true
    })
}

/// Deletes a user-saved Stage View layout preset by name (clearing `stage_active_layout` if it matched).
pub fn delete_stage_layout_preset(ctx: &egui::Context, name: &str) {
    update(ctx, |p| {
        p.stage_layout_presets.remove(name);
        if p.stage_active_layout.as_deref() == Some(name) {
            p.stage_active_layout = None;
        }
    });
}

/// Returns the list of built-in Stage View layout names hidden/deleted by the user.
pub fn stage_hidden_builtins(ctx: &egui::Context) -> Vec<String> {
    get(ctx).stage_hidden_builtins
}

/// Marks a built-in Stage View layout name as deleted/hidden.
pub fn hide_stage_builtin_layout(ctx: &egui::Context, name: &str) {
    let trimmed = name.trim().to_owned();
    if trimmed.is_empty() {
        return;
    }
    update(ctx, |p| {
        if !p.stage_hidden_builtins.contains(&trimmed) {
            p.stage_hidden_builtins.push(trimmed);
        }
    });
}

/// Unhides a built-in Stage View layout name if it had been deleted/hidden.
pub fn unhide_stage_builtin_layout(ctx: &egui::Context, name: &str) {
    let trimmed = name.trim();
    update(ctx, |p| {
        p.stage_hidden_builtins.retain(|n| n != trimmed);
    });
}

/// Restores all deleted/hidden built-in Stage View layout names.
pub fn restore_stage_builtin_layouts(ctx: &egui::Context) {
    update(ctx, |p| p.stage_hidden_builtins.clear());
}

/// True while continuous live meter / spectrum SysEx streaming is paused (DAW-friendly mode).
pub fn live_meters_paused(ctx: &egui::Context) -> bool {
    get(ctx).live_meters_paused
}

/// Enables or pauses continuous live meter / spectrum SysEx streaming (persisted across runs).
pub fn set_live_meters_paused(ctx: &egui::Context, paused: bool) {
    update(ctx, |p| p.live_meters_paused = paused);
}

/// True when die temperature is displayed in Fahrenheit.
pub fn temp_unit_fahrenheit(ctx: &egui::Context) -> bool {
    get(ctx).temp_unit_f
}

/// Remembers the display unit for die temperature.
pub fn set_temp_unit_fahrenheit(ctx: &egui::Context, fahrenheit: bool) {
    update(ctx, |p| p.temp_unit_f = fahrenheit);
}

/// True when Stage View blocks show live peak level meters.
pub fn stage_block_meters(ctx: &egui::Context) -> bool {
    get(ctx).stage_block_meters
}

/// Enables or disables live peak level meters on Stage View blocks (persisted across runs).
pub fn set_stage_block_meters(ctx: &egui::Context, on: bool) {
    update(ctx, |p| p.stage_block_meters = on);
}

/// Clears custom Stage View panel order, relative weights, custom section items, active layout name,
/// hidden built-in layouts, `"Default"` overrides, and free canvas layout back to defaults
/// (preserving other user-saved `stage_layout_presets`).
pub fn reset_stage_layout(ctx: &egui::Context) {
    update(ctx, |p| {
        p.stage_panel_order.clear();
        p.stage_panel_weights.clear();
        p.stage_section_items.clear();
        p.stage_canvas = None;
        p.stage_active_layout = None;
        p.stage_hidden_builtins.clear();
        p.stage_layout_presets.remove("Default");
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rename_active_custom_layout_preserves_unsaved_edits() {
        let ctx = egui::Context::default();
        let saved = vec![StageCanvasItem::new("widget:tuner", 0.0, 0.0, 2.0, 1.0)];
        let edited = vec![StageCanvasItem::new("widget:tuner", 3.0, 0.0, 2.0, 1.0)];
        save_stage_layout_preset(&ctx, "Old".into(), saved.clone());
        set_stage_canvas(&ctx, Some(edited.clone()));

        assert!(rename_stage_layout_preset(
            &ctx,
            "Old",
            " New ",
            vec![],
            false,
            true
        ));
        let p = get(&ctx);
        assert!(!p.stage_layout_presets.contains_key("Old"));
        assert_eq!(p.stage_layout_presets["New"], saved);
        assert_eq!(p.stage_active_layout.as_deref(), Some("New"));
        assert_eq!(p.stage_canvas, Some(edited));
        assert!(p.stage_hidden_builtins.is_empty());
    }

    #[test]
    fn rename_inactive_builtin_sanitizes_fallback_and_updates_visibility() {
        let ctx = egui::Context::default();
        let live = vec![StageCanvasItem::new("widget:tuner", 0.0, 0.0, 2.0, 1.0)];
        save_stage_layout_preset(&ctx, "Live".into(), live.clone());
        hide_stage_builtin_layout(&ctx, "New");
        let fallback = vec![
            StageCanvasItem::new(" ", 0.0, 0.0, 1.0, 1.0),
            StageCanvasItem::new("cc:gain", 0.0, 0.0, 0.0, 1.0),
        ];

        assert!(rename_stage_layout_preset(
            &ctx, "Old", " New ", fallback, true, false
        ));
        let p = get(&ctx);
        assert_eq!(p.stage_active_layout.as_deref(), Some("Live"));
        assert_eq!(p.stage_canvas, Some(live));
        assert_eq!(p.stage_hidden_builtins, ["Old"]);
        assert_eq!(
            p.stage_layout_presets["New"],
            vec![StageCanvasItem::new("cc:gain", 0.0, 0.0, STAGE_CANVAS_MIN_SPAN, 1.0)]
        );
    }

    #[test]
    fn rename_empty_or_unchanged_layout_name_preserves_all_prefs() {
        let ctx = egui::Context::default();
        save_stage_layout_preset(&ctx, "Old".into(), vec![]);
        let before = get(&ctx);
        for name in ["", "  ", "Old", " Old "] {
            assert!(!rename_stage_layout_preset(
                &ctx,
                "Old",
                name,
                vec![],
                true,
                true
            ));
            assert_eq!(get(&ctx), before);
        }
    }

    #[test]
    fn temp_unit_defaults_to_celsius_and_round_trips() {
        assert!(!UiPrefs::default().temp_unit_f);
        assert!(!serde_json::from_str::<UiPrefs>("{}").unwrap().temp_unit_f);

        let ctx = egui::Context::default();
        for fahrenheit in [true, false] {
            set_temp_unit_fahrenheit(&ctx, fahrenheit);
            assert_eq!(temp_unit_fahrenheit(&ctx), fahrenheit);
            let json = serde_json::to_string(&get(&ctx)).unwrap();
            let prefs: UiPrefs = serde_json::from_str(&json).unwrap();
            assert_eq!(prefs.temp_unit_f, fahrenheit);
        }
    }

    #[test]
    fn stage_block_meters_defaults_to_true_and_round_trips() {
        assert!(UiPrefs::default().stage_block_meters);
        assert!(serde_json::from_str::<UiPrefs>("{}").unwrap().stage_block_meters);

        let ctx = egui::Context::default();
        assert!(stage_block_meters(&ctx));
        for enabled in [false, true] {
            set_stage_block_meters(&ctx, enabled);
            assert_eq!(stage_block_meters(&ctx), enabled);
            let json = serde_json::to_string(&get(&ctx)).unwrap();
            let prefs: UiPrefs = serde_json::from_str(&json).unwrap();
            assert_eq!(prefs.stage_block_meters, enabled);
        }
    }

    #[test]
    fn half_step_and_legacy_integer_canvas_items_round_trip() {
        let json = r#"{"stage_canvas":[
            {"id":"cc:gain","col":2,"row":3,"cols":1,"rows":4},
            {"id":"cc:vol","col":2.5,"row":1.5,"cols":1.5,"rows":0.5}
        ]}"#;
        let prefs: UiPrefs = serde_json::from_str(json).unwrap();
        let canvas = prefs.stage_canvas.unwrap();
        assert_eq!(canvas[0], StageCanvasItem::new("cc:gain", 2.0, 3.0, 1.0, 4.0));
        assert_eq!(canvas[1], StageCanvasItem::new("cc:vol", 2.5, 1.5, 1.5, 0.5));
        let ctx = egui::Context::default();
        set_stage_canvas(&ctx, Some(vec![StageCanvasItem::new("cc:bass", 2.3, 1.6, 1.4, 0.4)]));
        assert_eq!(
            stage_canvas(&ctx).unwrap()[0],
            StageCanvasItem::new("cc:bass", 2.5, 1.5, 1.5, 0.5)
        );
    }

    #[test]
    fn round_trips_and_repairs_bad_values() {
        let dir = std::env::temp_dir().join(format!("openrig_ui_prefs_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("w.ui.json");
        let mut p = UiPrefs {
            zoom: 0.9,
            stage_fullscreen: false,
            ..UiPrefs::default()
        };
        p.flow_split.insert("rig".into(), 0.4);
        p.folded_panels.insert("rig_library".into(), true);
        p.flow_active_only.insert("rig".into(), true);
        p.stage_panel_order = vec!["stage_tuner".into(), "stage_preset".into()];
        p.stage_panel_weights.insert("stage_tuner".into(), 1.5);
        p.stage_panel_weights.insert("stage_notes".into(), 2.25);
        p.stage_section_items.insert(
            "stage_knobs".into(),
            vec![
                StageItemPref {
                    id: "fx:3:1".into(),
                    weight: 1.5,
                },
                StageItemPref {
                    id: "act:tap".into(),
                    weight: 0.8,
                },
            ],
        );
        p.stage_canvas = Some(vec![StageCanvasItem {
            members: vec!["cc:bass".into()],
            title: Some("Tuner + Bass".into()),
            slider_style: StageSliderStyle::Vertical,
            show_label: false,
            show_value: true,
            fill_tile: true,
            content_scale: 1.4,
            ..StageCanvasItem::new("widget:tuner", 0.0, 0.0, 12.0, 1.0)
        }]);
        p.stage_layout_presets.insert(
            "MixerRig".into(),
            vec![StageCanvasItem {
                slider_style: StageSliderStyle::Vertical,
                content_scale: 0.8,
                ..StageCanvasItem::new("cc:gain", 0.0, 0.0, 2.0, 4.0)
            }],
        );
        p.stage_active_layout = Some("MixerRig".into());
        p.stage_hidden_builtins = vec!["Live Minimal".into()];
        p.live_meters_paused = true;
        p.save(&path);
        assert_eq!(UiPrefs::load(&path), p);

        std::fs::write(
            &path,
            r#"{"zoom": 9.0, "flow_split": {"a": 3.0, "b": 0.5}, "stage_panel_weights": {"good": 1.25, "low": 0.1, "high": 9.0, "nan": null}, "stage_section_items": {"stage_fx": [{"id": " ", "weight": 1.0}, {"id": "fx:0:0", "weight": 9.0}, {"id": "toggle:1", "weight": 0.1}], "empty": []}, "stage_canvas": [{"id": "  ", "col": 0, "row": 0, "cols": 4, "rows": 1}, {"id": "cc:gain", "col": 11, "row": 99, "cols": 99, "rows": 99, "members": [" ", "cc:vol"], "title": "   ", "content_scale": 9.0}], "stage_layout_presets": {"  ": [{"id": "cc:gain"}], "Live": [{"id": "cc:vol", "cols": 6, "rows": 2, "content_scale": 0.0}]}, "stage_active_layout": "  ", "stage_hidden_builtins": [" ", "Live Minimal", "Live Minimal"]}"#,
        )
        .unwrap();
        let q = UiPrefs::load(&path);
        assert_eq!(q.zoom, MAX_ZOOM);
        assert_eq!(q.flow_split.len(), 1);
        assert!(q.stage_fullscreen);
        assert_eq!(q.stage_panel_weights.len(), 1);
        assert_eq!(q.stage_panel_weights.get("good").copied(), Some(1.25));
        let fx_items = q.stage_section_items.get("stage_fx").unwrap();
        assert_eq!(fx_items.len(), 2);
        assert_eq!(fx_items[0].id, "fx:0:0");
        assert_eq!(fx_items[0].weight, 3.0);
        assert_eq!(fx_items[1].id, "toggle:1");
        assert_eq!(fx_items[1].weight, 0.6);
        assert_eq!(q.stage_section_items.get("empty"), Some(&Vec::new()));
        let canvas = q.stage_canvas.as_ref().unwrap();
        assert_eq!(canvas.len(), 1);
        assert_eq!(
            canvas[0],
            StageCanvasItem {
                members: vec!["cc:vol".into()],
                content_scale: STAGE_CONTENT_SCALE_MAX,
                ..StageCanvasItem::new(
                    "cc:gain",
                    0.0,
                    STAGE_CANVAS_MAX_ROW as f32,
                    STAGE_CANVAS_COLS as f32,
                    STAGE_CANVAS_MAX_ROWS as f32,
                )
            }
        );
        assert_eq!(
            q.stage_layout_presets.get("Live").unwrap()[0].content_scale,
            STAGE_CONTENT_SCALE_MIN
        );
        assert_eq!(q.stage_layout_presets.len(), 1);
        assert_eq!(q.stage_layout_presets["Live"][0].cols, 6.0);
        assert!(q.stage_active_layout.is_none());
        assert_eq!(q.stage_hidden_builtins, vec!["Live Minimal".to_owned()]);
        assert!(UiPrefs::load(&dir.join("missing.json")) == UiPrefs::default());

        let ctx = egui::Context::default();
        hide_stage_builtin_layout(&ctx, "Mixer Faders");
        assert_eq!(stage_hidden_builtins(&ctx), vec!["Mixer Faders".to_owned()]);
        restore_stage_builtin_layouts(&ctx);
        assert!(stage_hidden_builtins(&ctx).is_empty());
        save_stage_layout_preset(&ctx, "Gig".into(), vec![canvas[0].clone()]);
        assert_eq!(stage_active_layout(&ctx).as_deref(), Some("Gig"));
        assert_eq!(stage_layout_presets(&ctx).len(), 1);
        reset_stage_layout(&ctx);
        assert!(stage_canvas(&ctx).is_none());
        assert!(stage_active_layout(&ctx).is_none());
        assert_eq!(stage_layout_presets(&ctx).len(), 1);
        delete_stage_layout_preset(&ctx, "Gig");
        assert!(stage_layout_presets(&ctx).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn panel_visible_with_default_honors_default_and_overrides() {
        let ctx = egui::Context::default();
        assert!(panel_visible_with_default(&ctx, "stage_tuner", true));
        assert!(!panel_visible_with_default(&ctx, "stage_signal_flow", false));

        set_panel_visible(&ctx, "stage_signal_flow", true, false);
        assert!(panel_visible_with_default(&ctx, "stage_signal_flow", false));
        set_panel_visible(&ctx, "stage_signal_flow", false, false);
        assert!(!panel_visible_with_default(&ctx, "stage_signal_flow", false));
        assert!(!get(&ctx).folded_panels.contains_key("stage_signal_flow"));
    }
}
