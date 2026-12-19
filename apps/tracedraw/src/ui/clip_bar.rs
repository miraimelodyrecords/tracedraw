//! The clip frame bar: with one clip frame selected (Pick tool), a bar
//! at the top left of the drawing window with Edit, Select Contents,
//! Extract Contents, the contents lock and Fit Contents (centre, fit,
//! fill, stretch); while the contents are edited, Finish. See
//! docs/behavior/clip-frame.md, The clip frame bar.

use crate::app::App;
use crate::i18n::tr;
use crate::theme::Tokens;
use crate::ui::tips::RichTip;
use egui::{Color32, Context, RichText};
use tracedraw_core::ShapeKind;

const GREEN: Color32 = Color32::from_rgb(0x1E, 0x9E, 0x3C);

/// How the contents are fitted to the frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FitContents {
    /// The contents' centre on the frame's centre; no scaling.
    Center,
    /// Scaled alike in both directions to fit inside the frame, centred.
    FitProportionally,
    /// Scaled alike to cover the frame, centred.
    FillProportionally,
    /// Scaled in each direction to the frame's box.
    Stretch,
}

impl FitContents {
    pub const ALL: [FitContents; 4] = [
        FitContents::Center,
        FitContents::FitProportionally,
        FitContents::FillProportionally,
        FitContents::Stretch,
    ];

    pub fn key(self) -> &'static str {
        match self {
            FitContents::Center => "clip.fit_center",
            FitContents::FitProportionally => "clip.fit_proportional",
            FitContents::FillProportionally => "clip.fill_proportional",
            FitContents::Stretch => "clip.stretch",
        }
    }
}

/// The one clip frame selected, when the bar applies.
fn selected_clip(app: &App) -> Option<tracedraw_core::ShapeId> {
    // Asked each frame: a large selection is not one clip frame, and
    // copying its objects to find that out took a good part of a frame.
    if app.selection.len() != 1 {
        return None;
    }
    let shapes = app.selected_shapes();
    match shapes.as_slice() {
        [s] if matches!(s.kind, ShapeKind::ClipFrame { .. }) => Some(s.id),
        _ => None,
    }
}

/// The clip frames selected, when the selection is two or more of them
/// and nothing else (up to 500, so a large selection costs little).
fn selected_clips(app: &App) -> Vec<tracedraw_core::ShapeId> {
    if app.selection.len() < 2 || app.selection.len() > 500 {
        return Vec::new();
    }
    let shapes = app.selected_shapes();
    if shapes
        .iter()
        .all(|s| matches!(s.kind, ShapeKind::ClipFrame { .. }))
    {
        shapes.iter().map(|s| s.id).collect()
    } else {
        Vec::new()
    }
}

pub fn show(app: &mut App, ctx: &Context) {
    let editing = app.clip_frame_edit.is_some();
    let clip = selected_clip(app);
    // Several clip frames picked: Fit Contents fits each (#6414).
    let several = if editing || clip.is_some() {
        Vec::new()
    } else {
        selected_clips(app)
    };
    let pick = app.tool == crate::tools::Tool::Pick;
    // Objects on a cloth picked: whether they are its background or
    // stickers.
    // A clip frame inside a cloth has them too, before its own buttons.
    let role = if pick && several.is_empty() && app.settings.cloth_tools {
        app.selection_cloth_role()
    } else {
        None
    };
    if !editing && (clip.is_none() && several.is_empty() && role.is_none() || !pick) {
        return;
    }
    let at = app.canvas_rect.min + egui::vec2(14.0, 14.0);
    // As wide as the drawing window lets it: in a narrow window its
    // buttons go on to another row instead of running over the panels
    // beside the drawing (#6295).
    let room = (app.canvas_rect.max.x - at.x - 14.0 - 2.0 * 10.0).max(80.0);
    egui::Area::new(egui::Id::new("clip_frame_bar"))
        .fixed_pos(at)
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(Tokens::panel())
                .stroke(egui::Stroke::new(1.0, Tokens::border()))
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_max_width(room);
                    ui.horizontal_wrapped(|ui| {
                        if editing {
                            finish_button(app, ui);
                            if app.symbol_edit_index().is_some() {
                                ui.separator();
                                cancel_symbol_button(app, ui);
                            }
                            // A clip frame inside the contents being
                            // edited has its buttons too (#4864).
                            if clip.is_none() && role.is_none() || !pick {
                                return;
                            }
                            ui.separator();
                        }
                        if let Some((_, background)) = role {
                            if role_buttons(ui, Some(background)) == Some(!background) {
                                app.set_selection_cloth_background(!background);
                            }
                            if clip.is_none() {
                                return;
                            }
                            ui.separator();
                        }
                        if !several.is_empty() {
                            fit_menu(app, ui, &several);
                            return;
                        }
                        let Some(clip) = clip else {
                            return;
                        };
                        let button = |ui: &mut egui::Ui, key: &str| {
                            ui.add(
                                crate::ui::btn_icons::Ib::with_text(key, RichText::new(tr(key)).color(Tokens::text()))
                                    .frame(false),
                            )
                            .rich_tip(tr(&format!("{key}_tip")))
                            .clicked()
                        };
                        if button(ui, "clip.edit") {
                            app.edit_clip_frame();
                            return;
                        }
                        ui.separator();
                        if button(ui, "clip.select_contents") {
                            app.select_clip_contents(clip);
                        }
                        if button(ui, "clip.extract") {
                            app.extract_keeping_frame(clip);
                            app.select(vec![clip]);
                        }
                        let locked = app.clip_frame_locked(clip);
                        if ui
                            .add(
                                crate::ui::btn_icons::Ib::with_text(
                                    "clip.lock",
                                    RichText::new(tr("clip.lock")).color(Tokens::text()),
                                )
                                .selected(locked)
                                .frame(locked),
                            )
                            .rich_tip(tr("clip.lock_tip"))
                            .clicked()
                        {
                            app.toggle_clip_frame_lock();
                        }
                        ui.separator();
                        fit_menu(app, ui, &[clip]);
                        // Off at first (Options > Clip Frames).
                        if app.settings.cloth_tools {
                            ui.separator();
                            cloth_controls(app, ui, clip);
                            ui.separator();
                            view_menu(app, ui, clip);
                        }
                    });
                });
        });
}

/// The Fit Contents button and its list, fitting each of `clips`.
fn fit_menu(app: &mut App, ui: &mut egui::Ui, clips: &[tracedraw_core::ShapeId]) {
    let resp = ui.add(
        crate::ui::btn_icons::Ib::with_text(
            "clip.fit_contents",
            RichText::new(format!("{} \u{23F7}", tr("clip.fit_contents"))).color(Tokens::text()),
        )
        .frame(false),
    );
    egui::Popup::menu(&resp)
        .id(egui::Id::new("clip_fit_menu"))
        .style(crate::ui::menus::menu_popup_style)
        .show(|ui| {
            crate::ui::menus::body(ui, |ui| {
                for mode in FitContents::ALL {
                    if crate::ui::menus::item(ui, mode.key(), "", true) {
                        app.fit_clips_contents(clips, mode);
                    }
                }

            })
        });
}

/// Background and Sticker, for objects on a cloth: which of the two they
/// are (`background`, None when some are each), and the one clicked that
/// they are not yet: Some(true) for Background (see
/// docs/behavior/clip-frame.md).
fn role_buttons(ui: &mut egui::Ui, background: Option<bool>) -> Option<bool> {
    let mut picked = None;
    for (key, is) in [("clip.cloth_background", true), ("clip.cloth_sticker", false)] {
        let on = background == Some(is);
        if ui
            .add(egui::Button::new(RichText::new(tr(key)).color(Tokens::text())).selected(on).frame(on))
            .rich_tip(tr(&format!("{key}_tip")))
            .clicked()
            && !on
        {
            picked = Some(is);
        }
    }
    picked
}

/// Cloth (on and off), and with it on the grid's columns and rows and
/// Smooth Out (see docs/behavior/clip-frame.md).
fn cloth_controls(app: &mut App, ui: &mut egui::Ui, clip: tracedraw_core::ShapeId) {
    let cloth = app.clip_cloth(clip);
    let on = cloth.is_some();
    if ui
        .add(
            crate::ui::btn_icons::Ib::with_text(
                "clip.cloth",
                RichText::new(tr("clip.cloth")).color(Tokens::text()),
            )
            .selected(on)
            .frame(on),
        )
        .rich_tip(tr("clip.cloth_tip"))
        .clicked()
    {
        app.toggle_clip_cloth(clip);
        return;
    }
    let Some((cols, rows, pulled, by_hand)) = cloth else {
        return;
    };
    // Everything on it a background or stickers, with something on it.
    let holds = app.doc().find_shape(clip).is_some_and(
        |s| matches!(&s.kind, tracedraw_core::ShapeKind::ClipFrame { contents, .. } if !contents.is_empty()),
    );
    if holds {
        if let Some(on) = role_buttons(ui, app.clip_cloth_role(clip)) {
            app.set_clip_cloth_background(clip, on);
        }
        ui.separator();
    }
    let range = tracedraw_core::cloth::MIN_CELLS..=tracedraw_core::cloth::MAX_CELLS;
    let (mut c, mut r) = (cols, rows);
    ui.label(RichText::new(tr("clip.cloth_grid")).color(Tokens::text()))
        .rich_tip(tr("clip.cloth_grid_tip"));
    let a = ui.add(egui::DragValue::new(&mut c).range(range.clone()).speed(0.2));
    ui.label(RichText::new("\u{00D7}").color(Tokens::text()));
    let b = ui.add(egui::DragValue::new(&mut r).range(range).speed(0.2));
    if (a.changed() || b.changed()) && (c, r) != (cols, rows) {
        app.set_clip_cloth_cells(clip, c, r);
    }
    if ui
        .add_enabled(
            pulled,
            egui::Button::new(RichText::new(tr("clip.cloth_smooth")).color(Tokens::text())).frame(false),
        )
        .rich_tip(tr("clip.cloth_smooth_tip"))
        .clicked()
    {
        app.smooth_out_clip_cloth(clip);
    }
    if ui
        .add_enabled(
            by_hand,
            egui::Button::new(RichText::new(tr("clip.cloth_auto_corners")).color(Tokens::text())).frame(false),
        )
        .rich_tip(tr("clip.cloth_auto_corners_tip"))
        .clicked()
    {
        app.auto_clip_cloth_corners(clip);
    }
    ui.separator();
    let drawing = app.cloth_drawing(clip, true);
    if ui
        .add(
            egui::Button::new(RichText::new(tr("clip.cloth_draw_crease")).color(Tokens::text()))
                .selected(drawing)
                .frame(drawing),
        )
        .rich_tip(tr("clip.cloth_draw_crease_tip"))
        .clicked()
    {
        app.toggle_cloth_crease_drawing(clip);
    }
    if ui
        .add_enabled(
            app.clip_cloth_creases(clip) > 0,
            egui::Button::new(RichText::new(tr("clip.cloth_clear_creases")).color(Tokens::text())).frame(false),
        )
        .rich_tip(tr("clip.cloth_clear_creases_tip"))
        .clicked()
    {
        app.clear_clip_cloth_creases(clip);
    }

    ui.separator();
    let drawing = app.cloth_drawing(clip, false);
    if ui
        .add(
            egui::Button::new(RichText::new(tr("clip.cloth_draw_wrinkle")).color(Tokens::text()))
                .selected(drawing)
                .frame(drawing),
        )
        .rich_tip(tr("clip.cloth_draw_wrinkle_tip"))
        .clicked()
    {
        app.toggle_cloth_wrinkle_drawing(clip);
    }
    if let Some((k, width, strength)) = app.clip_cloth_wrinkle(clip) {
        let (mut w, mut s) = (width * 100.0, strength * 100.0);
        ui.label(RichText::new(tr("clip.cloth_wrinkle_width")).color(Tokens::text()))
            .rich_tip(tr("clip.cloth_wrinkle_width_tip"));
        let a = ui.add(egui::DragValue::new(&mut w).range(0.5..=50.0).speed(0.2).suffix(" %"));
        ui.label(RichText::new(tr("clip.cloth_wrinkle_strength")).color(Tokens::text()))
            .rich_tip(tr("clip.cloth_wrinkle_strength_tip"));
        let max = tracedraw_core::cloth::WRINKLE_MAX_STRENGTH * 100.0;
        let b = ui.add(egui::DragValue::new(&mut s).range(0.0..=max).speed(0.5).suffix(" %"));
        if a.changed() || b.changed() {
            app.set_clip_cloth_wrinkle(clip, k, w / 100.0, s / 100.0);
        }
        if ui
            .add(egui::Button::new(RichText::new(tr("clip.cloth_clear_wrinkles")).color(Tokens::text())).frame(false))
            .rich_tip(tr("clip.cloth_clear_wrinkles_tip"))
            .clicked()
        {
            app.clear_clip_cloth_wrinkles(clip);
        }
    }
}

/// Colours offered for the cloth's grid, besides any other picked.
const GRID_COLORS: [[u8; 3]; 6] = [
    [24, 170, 90],
    [230, 40, 160],
    [255, 140, 0],
    [0, 190, 210],
    [255, 255, 255],
    [30, 30, 30],
];

/// The View list: what the canvas shows over a selected clip frame, the
/// cloth's grid (and its colour) and the dashed outlines of the contents
/// and of the frame, each also in Options > Display.
fn view_menu(app: &mut App, ui: &mut egui::Ui, clip: tracedraw_core::ShapeId) {
    let resp = ui.add(
        crate::ui::btn_icons::Ib::with_text(
            "clip.view",
            RichText::new(format!("{} \u{23F7}", tr("clip.view"))).color(Tokens::text()),
        )
        .frame(false),
    );
    let resp = resp.rich_tip(tr("clip.view_tip"));
    let cloth = app.clip_cloth(clip).is_some();
    egui::Popup::menu(&resp)
        .id(egui::Id::new("clip_view_menu"))
        .style(crate::ui::menus::menu_popup_style)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            crate::ui::menus::body(ui, |ui| {
              egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 10.0);
                ui.spacing_mut().icon_spacing = 8.0;
                ui.add_enabled_ui(cloth, |ui| {
                    ui.checkbox(&mut app.settings.cloth_grid, tr("clip.view_grid"))
                        .rich_tip(tr("clip.view_grid_tip"));
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.add_space(28.0);
                        ui.label(RichText::new(tr("clip.view_grid_color")).color(Tokens::text()));
                        for rgb in GRID_COLORS {
                            let c = tracedraw_core::Color::rgb8(rgb[0], rgb[1], rgb[2]);
                            let (r, chip) =
                                ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::click());
                            let chosen = app.settings.cloth_grid_color.to_rgb8() == rgb;
                            ui.painter().rect_filled(r, 2.0, Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
                            ui.painter().rect_stroke(
                                r,
                                2.0,
                                egui::Stroke::new(if chosen { 2.0 } else { 1.0 }, Tokens::text()),
                                egui::StrokeKind::Outside,
                            );
                            if chip.clicked() {
                                app.settings.cloth_grid_color = c;
                            }
                        }
                        let mut c = app.settings.cloth_grid_color;
                        if crate::ui::color_picker::color_button(ui, &mut c) {
                            app.settings.cloth_grid_color = c;
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(tr("clip.view_checker")).color(Tokens::text()))
                            .rich_tip(tr("clip.view_checker_tip"));
                        let range = 0.0..=100.0;
                        let mut resp = ui.add(crate::ui::Rail(
                            egui::Slider::new(&mut app.settings.cloth_checker_opacity, range.clone())
                                .suffix(" %")
                                .max_decimals(0),
                        ));
                        crate::ui::slider::wheel_on_hover(
                            ui,
                            &mut resp,
                            &mut app.settings.cloth_checker_opacity,
                            range,
                            1.0,
                        );
                    });
                });
                });
            })
        });
}

/// The Finish button with its green tick, as the symmetry bar has it.
fn finish_button(app: &mut App, ui: &mut egui::Ui) {
    // Inside a frame inside another, how many levels Finish goes back
    // out of in all (#4864).
    let depth = app.clip_edit_outer.len();
    let label = if depth > 0 {
        format!("      {} ({})", tr("clip.finish"), depth + 1)
    } else {
        format!("      {}", tr("clip.finish"))
    };
    let finish = ui
        .add(
            egui::Button::new(RichText::new(label).color(Tokens::text()))
            .frame(false),
        )
        .rich_tip(tr(if app.symbol_edit_index().is_some() {
            "menu.object.symbol_finish"
        } else {
            "menu.object.clip_frame_finish"
        }));
    let r = finish.rect;
    ui.painter().text(
        egui::pos2(r.left() + 2.0, r.center().y),
        egui::Align2::LEFT_CENTER,
        "\u{2714}",
        egui::FontId::proportional(16.0),
        GREEN,
    );
    if finish.clicked() {
        app.finish_clip_frame_edit();
    }
}

/// Cancel beside Finish on the bar while a symbol is edited on its
/// clean sheet.
fn cancel_symbol_button(app: &mut App, ui: &mut egui::Ui) {
    if ui
        .add(
            crate::ui::btn_icons::Ib::with_text(
                "docker.cancel_symbol_edit",
                RichText::new(tr("docker.cancel_symbol_edit")).color(Tokens::text()),
            )
            .frame(false),
        )
        .rich_tip(tr("docker.cancel_symbol_edit_tip"))
        .clicked()
    {
        app.cancel_symbol_edit();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tracedraw_core::geometry::Rect;
    use tracedraw_core::{Color, Command, Fill, Shape};

    /// #6295: in a narrow drawing window (a phone held upright) the clip
    /// frame bar stays inside it, its buttons on more rows, instead of
    /// running over the panels beside the drawing; in a wide one it is
    /// one row, as before.
    #[test]
    fn the_clip_frame_bar_stays_inside_a_narrow_drawing_window() {
        let ctx = crate::theme::ui_context();
        App::setup_context(&ctx);
        let mut app = App::headless();
        let layer = app.active_layer().unwrap();
        let add = |app: &mut App, r: Rect| {
            let id = app.engine.new_shape_id();
            let mut s = Shape::new(id, ShapeKind::Rect { rect: r, radius: 0.0, corners: None });
            s.fill = Fill::Solid(Color::rgb8(200, 0, 0));
            app.run(Command::AddShape { layer, shape: s });
            id
        };
        let frame = add(&mut app, Rect::new(0.0, 0.0, 40.0, 40.0));
        let inside = add(&mut app, Rect::new(5.0, 5.0, 20.0, 20.0));
        app.place_inside(vec![inside], frame);
        let clip = app
            .doc()
            .all_layers()
            .flat_map(|l| &l.shapes)
            .find(|s| matches!(s.kind, ShapeKind::ClipFrame { .. }))
            .map(|s| s.id)
            .expect("a clip frame");
        app.select(vec![clip]);
        app.tool = crate::tools::Tool::Pick;
        let bar = |app: &mut App, canvas: egui::Rect| {
            app.canvas_rect = canvas;
            let mut rect = None;
            for _ in 0..3 {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0))),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| show(app, ui.ctx()));
                out.textures_delta.clear();
                rect = ctx.memory(|m| m.area_rect(egui::Id::new("clip_frame_bar")));
            }
            rect.expect("the bar shows")
        };
        let narrow = egui::Rect::from_min_size(egui::pos2(100.0, 50.0), egui::vec2(300.0, 700.0));
        let r = bar(&mut app, narrow);
        assert!(r.max.x <= narrow.max.x, "{r:?} past {narrow:?}");
        let wide = egui::Rect::from_min_size(egui::pos2(100.0, 50.0), egui::vec2(1200.0, 700.0));
        let w = bar(&mut app, wide);
        assert!(w.height() < r.height(), "one row when there is room: {w:?} {r:?}");
    }

    /// The bar of a clip frame is the one it always was until the cloth's
    /// option is turned on; then it has Cloth and View too. What lies on a
    /// cloth shows Background and Sticker only then.
    #[test]
    fn the_bar_shows_the_cloth_only_with_its_option_on() {
        let ctx = crate::theme::ui_context();
        App::setup_context(&ctx);
        let mut app = App::headless();
        let layer = app.active_layer().unwrap();
        let add = |app: &mut App, r: Rect| {
            let id = app.engine.new_shape_id();
            let s = Shape::new(id, ShapeKind::Rect { rect: r, radius: 0.0, corners: None });
            app.run(Command::AddShape { layer, shape: s });
            id
        };
        let frame = add(&mut app, Rect::new(0.0, 0.0, 40.0, 40.0));
        let inside = add(&mut app, Rect::new(5.0, 5.0, 20.0, 20.0));
        app.place_inside(vec![inside], frame);
        app.tool = crate::tools::Tool::Pick;
        app.canvas_rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1300.0, 800.0));
        fn words(shape: &egui::Shape, out: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(t) => out.push(t.galley.text().to_owned()),
                egui::Shape::Vec(v) => v.iter().for_each(|s| words(s, out)),
                _ => {}
            }
        }
        let shown = |app: &mut App| {
            let mut all = Vec::new();
            for _ in 0..3 {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0))),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| show(app, ui.ctx()));
                out.textures_delta.clear();
                all.clear();
                out.shapes.iter().for_each(|s| words(&s.shape, &mut all));
            }
            all
        };
        let has = |words: &[String], key: &str| words.iter().any(|w| w.starts_with(&tr(key)));
        app.select(vec![frame]);
        let off = shown(&mut app);
        assert!(has(&off, "clip.edit") && has(&off, "clip.fit_contents"), "{off:?}");
        assert!(!has(&off, "clip.cloth") && !has(&off, "clip.view"), "{off:?}");
        app.settings.cloth_tools = true;
        let on = shown(&mut app);
        assert!(has(&on, "clip.cloth") && has(&on, "clip.view"), "{on:?}");
        app.toggle_clip_cloth(frame);
        app.select(vec![inside]);
        assert!(has(&shown(&mut app), "clip.cloth_sticker"));
        app.settings.cloth_tools = false;
        assert!(!has(&shown(&mut app), "clip.cloth_sticker"));
    }
}
