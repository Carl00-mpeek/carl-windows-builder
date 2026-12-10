//! Arayuzun gorunumu: CarlUI ile ayni tasarim dili (koyu cam zemin, ince
//! kenarli kartlar, sagda duran anahtarlar, Segoe yazi tipi ve simgeleri).
//! Olculer ve renkler CarlUI'nin `carlui-ui/paint.rs` dosyasindaki degerlerdir.

use crate::lang::t;
use crate::tr;
use eframe::egui::{
    self, pos2, text::LayoutJob, vec2, Align2, Color32, CornerRadius, FontData, FontDefinitions,
    FontFamily, FontId, Galley, Id, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, TextFormat,
    Ui, WidgetInfo, WidgetType,
};
use std::sync::Arc;

pub const ACCENT: Color32 = Color32::from_rgb(0x4F, 0x8B, 0xFF);
pub const GREEN: Color32 = Color32::from_rgb(0x6C, 0xCB, 0x5F);
pub const ORANGE: Color32 = Color32::from_rgb(0xFF, 0xB4, 0x54);
pub const RED: Color32 = Color32::from_rgb(0xFF, 0x6B, 0x6B);
pub const BACKDROP: Color32 = Color32::from_rgb(0x1B, 0x1B, 0x1D);
pub const SIDEBAR: Color32 = Color32::from_rgb(0x17, 0x17, 0x19);
/// Vurgu rengi ustundeki koyu yazi.
const INK: Color32 = Color32::from_rgb(0x0B, 0x10, 0x1C);

/// Icerik sutununun en genis hali.
pub const WIDTH_MAX: f32 = 780.0;
const GAP: f32 = 6.0;
/// Bundan dar alanda iki sutunlu kartlar tek sutuna iner.
const PAIR_MIN: f32 = 560.0;

/// Segoe MDL2 Assets / Segoe Fluent Icons simgeleri.
pub mod icon {
    pub const DISC: char = '\u{E958}';
    pub const APPS: char = '\u{E71D}';
    pub const LOCK: char = '\u{E72E}';
    pub const GEAR: char = '\u{E713}';
    pub const PLAY: char = '\u{E768}';
    pub const OPEN: char = '\u{E8E5}';
    pub const SAVE: char = '\u{E74E}';
    pub const FOLDER: char = '\u{ED25}';
    pub const REFRESH: char = '\u{E72C}';
    pub const SEARCH: char = '\u{E721}';
    pub const CLOSE: char = '\u{E711}';
    pub const CHECK: char = '\u{E73E}';
    pub const WARNING: char = '\u{E7BA}';
    pub const SHIELD: char = '\u{EA18}';
    pub const COPY: char = '\u{E8C8}';
    pub const INFO: char = '\u{E946}';
    pub const TEST: char = '\u{E9D9}';
    pub const DOWNLOAD: char = '\u{E896}';
    pub const USB: char = '\u{E88E}';
    pub const WIN_MINIMIZE: char = '\u{E921}';
    pub const WIN_MAXIMIZE: char = '\u{E922}';
    pub const WIN_RESTORE: char = '\u{E923}';
    pub const WIN_CLOSE: char = '\u{E8BB}';
}

/// Beyazin `a` (0..1) saydamliktaki hali.
pub fn white(a: f32) -> Color32 {
    // from_white_alpha dogrusal uzayda karistirir ve cok parlak cikar.
    let a = (a.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgba_premultiplied(a, a, a, a)
}

fn black(a: f32) -> Color32 {
    Color32::from_black_alpha((a * 255.0).round() as u8)
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn icons(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("icons".into()))
}

pub fn install(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    ctx.set_theme(egui::Theme::Dark);
    ctx.style_mut_of(egui::Theme::Dark, |s| {
        use egui::TextStyle::*;
        s.text_styles.insert(Body, FontId::proportional(13.5));
        s.text_styles.insert(Button, FontId::proportional(13.0));
        s.text_styles.insert(Small, FontId::proportional(12.0));
        s.text_styles.insert(Monospace, FontId::monospace(12.0));
        s.text_styles.insert(Heading, bold(24.0));
        s.spacing.item_spacing = vec2(8.0, GAP);
        s.spacing.button_padding = vec2(12.0, 6.0);
        s.spacing.interact_size.y = 30.0;
        s.spacing.scroll = egui::style::ScrollStyle::thin();
        s.interaction.selectable_labels = false;

        let v = &mut s.visuals;
        v.panel_fill = BACKDROP;
        v.window_fill = Color32::from_rgb(0x24, 0x24, 0x28);
        v.window_stroke = Stroke::new(1.0_f32, white(0.12));
        v.window_corner_radius = CornerRadius::same(12);
        v.extreme_bg_color = black(0.22);
        v.selection.bg_fill = ACCENT.gamma_multiply(0.45);
        v.selection.stroke = Stroke::new(1.0_f32, ACCENT);
        v.hyperlink_color = ACCENT;
        v.warn_fg_color = ORANGE;
        v.error_fg_color = RED;
        let w = &mut v.widgets;
        for (state, fill, edge, text) in [
            (&mut w.noninteractive, 0.045, white(0.07), 0.92),
            (&mut w.inactive, 0.06, white(0.10), 0.92),
            (&mut w.hovered, 0.12, ACCENT.gamma_multiply(0.6), 1.0),
            (&mut w.active, 0.16, ACCENT, 1.0),
            (&mut w.open, 0.12, white(0.12), 1.0),
        ] {
            state.bg_fill = white(fill);
            state.weak_bg_fill = white(fill);
            state.bg_stroke = Stroke::new(1.0_f32, edge);
            state.fg_stroke = Stroke::new(1.0_f32, white(text));
            state.corner_radius = CornerRadius::same(6);
            state.expansion = 0.0;
        }
    });
}

/// Windows'un kendi yazi tipleri; bulunamayan icin egui'nin yazi tipi kalir.
fn fonts() -> FontDefinitions {
    let mut defs = FontDefinitions::default();
    let dir = std::env::var_os("WINDIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| r"C:\Windows".into())
        .join("Fonts");
    let fallback = defs.families[&FontFamily::Proportional].clone();
    for (family, files) in [
        (FontFamily::Proportional, &["segoeui.ttf"][..]),
        (FontFamily::Name("bold".into()), &["seguisb.ttf"]),
        (
            FontFamily::Name("icons".into()),
            &["SegoeIcons.ttf", "segmdl2.ttf"],
        ),
        (FontFamily::Monospace, &["consola.ttf"]),
    ] {
        let list = defs
            .families
            .entry(family)
            .or_insert_with(|| fallback.clone());
        for file in files {
            if let Ok(bytes) = std::fs::read(dir.join(file)) {
                list.insert(0, file.to_string());
                defs.font_data
                    .insert(file.to_string(), Arc::new(FontData::from_owned(bytes)));
                break;
            }
        }
    }
    defs
}

/// Pencere ve gorev cubugu simgesi.
pub fn window_icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../assets/logo.png")).expect("logo.png")
}

/// Logoyu `size` nokta boyutunda cizer.
pub fn logo(ui: &mut Ui, size: f32) {
    let id = Id::new("look-logo");
    let cached = ui.data(|d| d.get_temp::<egui::TextureHandle>(id));
    let texture = cached.unwrap_or_else(|| {
        let icon = window_icon();
        let side = [icon.width as usize, icon.height as usize];
        let image = egui::ColorImage::from_rgba_unmultiplied(side, &icon.rgba);
        // Kucultulunce kenarlar tirtikli olmasin.
        let options = egui::TextureOptions {
            mipmap_mode: Some(egui::TextureFilter::Linear),
            ..egui::TextureOptions::LINEAR
        };
        let texture = ui.ctx().load_texture("logo", image, options);
        ui.data_mut(|d| d.insert_temp(id, texture.clone()));
        texture
    });
    ui.add(egui::Image::new(&texture).fit_to_exact_size(vec2(size, size)));
}

// ---- Yazi ----

// Tasarim kurali: sayfada uzun aciklama yazilmaz. Aciklama "i" dugmesine konur
// (`info`); fare 1 saniye ustunde durunca gorunur, tiklayinca baska bir yere
// tiklanana kadar acik kalir. `dim` yalnizca kisa durum yazilari icindir.

/// Sayfa basligi; `note` basligin yanindaki "i" dugmesinde durur.
pub fn title(ui: &mut Ui, text: &str, note: &str) {
    ui.horizontal(|ui| {
        ui.heading(text);
        if !note.is_empty() {
            info(ui, text, note);
        }
    });
    ui.add_space(8.0);
}

pub fn section(ui: &mut Ui, text: &str) {
    section_info(ui, text, "");
}

/// Bolum basligi; `note` bossa "i" dugmesi cizilmez.
pub fn section_info(ui: &mut Ui, text: &str, note: &str) {
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(text).font(bold(13.0)).color(white(0.7)));
        if !note.is_empty() {
            info(ui, text, note);
        }
    });
}

/// Satir icinde "i" dugmesi; `name` ekran okuyucuya ve kimlige gider.
pub fn info(ui: &mut Ui, name: &str, text: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
    info_at(ui, rect.center(), name, text);
}

pub fn dim(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(12.5).color(white(0.6)));
}

pub fn glyph(ui: &mut Ui, g: char, size: f32, color: Color32) {
    ui.label(RichText::new(g).font(icons(size)).color(color));
}

// ---- Kartlar ----

fn card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(white(0.045))
        .stroke(Stroke::new(1.0_f32, white(0.07)))
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(16, 12))
}

pub fn card<T>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> T) -> T {
    card_frame()
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// Renkli uyari/durum karti; sagdaki denetimler `controls` icinde (sagdan sola).
pub fn notice(ui: &mut Ui, g: char, color: Color32, text: &str, controls: impl FnOnce(&mut Ui)) {
    card_frame()
        .fill(color.gamma_multiply(0.10))
        .stroke(Stroke::new(1.0_f32, color.gamma_multiply(0.35)))
        .inner_margin(egui::Margin::symmetric(14, 8))
        .show(ui, |ui| {
            let width = ui.available_width();
            let font = FontId::proportional(13.5);
            let galley = ui
                .painter()
                .layout(text.into(), font, Color32::WHITE, width - 210.0);
            let size = vec2(width, galley.size().y.max(30.0));
            let layout = egui::Layout::right_to_left(egui::Align::Center);
            ui.allocate_ui_with_layout(size, layout, |ui| {
                controls(ui);
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    glyph(ui, g, 15.0, color);
                    ui.add(egui::Label::new(text).wrap());
                });
            });
        });
}

/// Buyuk degerli kucuk ozet karti.
pub fn stat(ui: &mut Ui, name: &str, value: &str) {
    card(ui, |ui| {
        ui.label(RichText::new(name).size(12.0).color(white(0.6)));
        ui.add(egui::Label::new(RichText::new(value).font(bold(16.0))).truncate())
            .on_hover_text(value);
    });
}

// ---- Dugmeler ve kutular ----

pub fn button(g: char, text: &str) -> egui::Button<'static> {
    egui::Button::new(labelled(g, text, Color32::PLACEHOLDER))
}

/// Sayfanin asil eylemi: vurgu renkli dugme.
pub fn primary(g: char, text: &str) -> egui::Button<'static> {
    egui::Button::new(labelled(g, text, INK))
        .fill(ACCENT)
        .min_size(vec2(130.0, 36.0))
}

fn labelled(g: char, text: &str, color: Color32) -> LayoutJob {
    let format = |font_id| TextFormat {
        font_id,
        color,
        valign: egui::Align::Center,
        ..Default::default()
    };
    let mut job = LayoutJob::default();
    job.append(&g.to_string(), 0.0, format(icons(13.0)));
    job.append(text, 8.0, format(FontId::proportional(13.0)));
    job
}

pub fn input(value: &mut String) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(value)
        .margin(egui::Margin::symmetric(10, 7))
        .font(FontId::proportional(13.0))
}

pub fn search(ui: &mut Ui, value: &mut String) {
    let edit = input(value)
        .margin(egui::Margin {
            left: 32,
            right: 10,
            top: 7,
            bottom: 7,
        })
        .hint_text(t("Ara", "Search"))
        .desired_width(ui.available_width().min(220.0) - 42.0);
    // Donen alan ic boslugu saymaz; simge o boslugun ortasina gelir.
    let rect = ui.add(edit).rect;
    ui.painter().text(
        pos2(rect.left() - 16.0, rect.center().y),
        Align2::CENTER_CENTER,
        icon::SEARCH,
        icons(12.0),
        white(0.55),
    );
}

/// Bolumlu secici; tiklanan secenegi dondurur.
pub fn segments(ui: &mut Ui, items: &[&str], selected: Option<usize>, each: f32) -> Option<usize> {
    let (rect, _) = ui.allocate_exact_size(vec2(each * items.len() as f32, 32.0), Sense::hover());
    ui.painter().rect(
        rect,
        7.0,
        white(0.06),
        Stroke::new(1.0_f32, white(0.08)),
        StrokeKind::Inside,
    );
    let mut clicked = None;
    for (i, label) in items.iter().enumerate() {
        let min = pos2(rect.left() + each * i as f32, rect.top());
        let cell = Rect::from_min_size(min, vec2(each, rect.height())).shrink(3.0);
        let on = selected == Some(i);
        let response = ui.interact(cell, ui.id().with(("segment", label)), Sense::click());
        let enabled = ui.is_enabled();
        response.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, enabled, on, *label));
        if response.clicked() {
            clicked = Some(i);
        }
        let (fill, text, font) = if on {
            (ACCENT, INK, bold(13.0))
        } else if response.hovered() {
            (white(0.08), white(0.95), FontId::proportional(13.0))
        } else {
            (Color32::TRANSPARENT, white(0.9), FontId::proportional(13.0))
        };
        let p = ui.painter();
        p.rect_filled(cell, 5.0, fill);
        p.text(cell.center(), Align2::CENTER_CENTER, label, font, text);
        focus_ring(ui, &response, cell, 5.0);
    }
    clicked
}

fn focus_ring(ui: &Ui, response: &egui::Response, rect: Rect, radius: f32) {
    if response.has_focus() {
        let stroke = Stroke::new(1.5_f32, ACCENT);
        ui.painter()
            .rect_stroke(rect, radius, stroke, StrokeKind::Outside);
    }
}

// ---- Pencere cercevesi ----

/// Pencerenin ustundeki tasima seridinin yuksekligi.
pub const BAR: f32 = 34.0;

fn maximized(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.viewport().maximized.unwrap_or(false))
}

/// Pencereyi tasiyan alan; cift tiklama buyutur ya da geri kucultur.
pub fn window_drag(ui: &Ui, rect: Rect) {
    let response = ui.interact(rect, ui.id().with("drag"), Sense::click_and_drag());
    let ctx = ui.ctx();
    if response.double_clicked() {
        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized(ctx)));
    } else if response.drag_started_by(egui::PointerButton::Primary) {
        ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
}

/// Sayfanin ustundeki tasima alani ve sagdaki pencere dugmeleri.
pub fn window_bar(ui: &mut Ui) {
    let bar = ui.max_rect();
    window_drag(ui, bar);
    let big = maximized(ui.ctx());
    let resize = if big {
        (icon::WIN_RESTORE, t("Önceki boyut", "Restore"))
    } else {
        (icon::WIN_MAXIMIZE, t("Ekranı kapla", "Maximize"))
    };
    use egui::ViewportCommand::{Close, Maximized, Minimized};
    let size = vec2(46.0, bar.height());
    for (i, ((g, name), command)) in [
        (
            (icon::WIN_CLOSE, t("Pencereyi kapat", "Close window")),
            Close,
        ),
        (resize, Maximized(!big)),
        (
            (icon::WIN_MINIMIZE, t("Simge durumuna küçült", "Minimize")),
            Minimized(true),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let min = pos2(bar.right() - size.x * (i + 1) as f32, bar.top());
        let rect = Rect::from_min_size(min, size);
        let response = ui.interact(rect, ui.id().with(("window", i)), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, name));
        let fill = match (response.hovered(), i) {
            (false, _) => Color32::TRANSPARENT,
            (true, 0) => Color32::from_rgb(0xC4, 0x2B, 0x1C),
            (true, _) => white(0.08),
        };
        let p = ui.painter();
        p.rect_filled(rect, 0.0, fill);
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            g,
            icons(10.0),
            white(0.92),
        );
        focus_ring(ui, &response, rect.shrink(2.0), 4.0);
        if response.clicked() {
            ui.ctx().send_viewport_cmd(command);
        }
    }
}

/// Cercevesiz pencerenin kenarlarindan boyutlandirilmasi ve ince kenar cizgisi.
pub fn window_edges(ctx: &egui::Context) {
    use egui::{CursorIcon as C, ResizeDirection as D};
    const GRIP: f32 = 5.0;
    if maximized(ctx) {
        return;
    }
    let screen = ctx.screen_rect();
    ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        Id::new("window-edge"),
    ))
    .rect_stroke(
        screen,
        0.0,
        Stroke::new(1.0_f32, white(0.14)),
        StrokeKind::Inside,
    );
    let (at, pressed, held) = ctx.input(|i| {
        (
            i.pointer.hover_pos(),
            i.pointer.primary_pressed(),
            i.pointer.any_down(),
        )
    });
    // Basili fareyle kenara gelmek (ornegin metin secerken) boyutlandirma degildir.
    let Some(at) = at.filter(|_| pressed || !held) else {
        return;
    };
    let (w, e) = (at.x < screen.left() + GRIP, at.x > screen.right() - GRIP);
    let (n, s) = (at.y < screen.top() + GRIP, at.y > screen.bottom() - GRIP);
    let (cursor, direction) = match (n, s, w, e) {
        (true, _, true, _) => (C::ResizeNwSe, D::NorthWest),
        (true, _, _, true) => (C::ResizeNeSw, D::NorthEast),
        (_, true, true, _) => (C::ResizeNeSw, D::SouthWest),
        (_, true, _, true) => (C::ResizeNwSe, D::SouthEast),
        (true, ..) => (C::ResizeVertical, D::North),
        (_, true, ..) => (C::ResizeVertical, D::South),
        (_, _, true, _) => (C::ResizeHorizontal, D::West),
        (_, _, _, true) => (C::ResizeHorizontal, D::East),
        _ => return,
    };
    ctx.set_cursor_icon(cursor);
    if pressed {
        ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(direction));
    }
}

// ---- Kenar cubugu ----

/// Kenar cubugu satiri; `badge` sagda soluk yazilir.
pub fn nav(ui: &mut Ui, g: char, text: &str, badge: &str, selected: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::selected(WidgetType::Button, enabled, selected, text));
    let t = ui.ctx().animate_bool_responsive(response.id, selected);
    let p = ui.painter();
    let hover: f32 = if response.hovered() { 0.06 } else { 0.0 };
    p.rect_filled(rect, 7.0, white(hover.max(0.10 * t)));
    if t > 0.0 {
        let bar = vec2(3.0, 18.0 * t);
        let at = Rect::from_center_size(pos2(rect.left() + 1.5, rect.center().y), bar);
        p.rect_filled(at, 1.5, ACCENT);
    }
    let y = rect.center().y;
    let font = if selected {
        bold(13.5)
    } else {
        FontId::proportional(13.5)
    };
    let left = rect.left();
    p.text(
        pos2(left + 22.0, y),
        Align2::CENTER_CENTER,
        g,
        icons(15.0),
        white(0.9),
    );
    p.text(
        pos2(left + 42.0, y),
        Align2::LEFT_CENTER,
        text,
        font,
        white(0.92),
    );
    p.text(
        pos2(rect.right() - 12.0, y),
        Align2::RIGHT_CENTER,
        badge,
        FontId::proportional(12.0),
        white(0.5),
    );
    focus_ring(ui, &response, rect, 7.0);
    response.clicked()
}

// ---- Bilgi simgesi ----

/// Acik (ya da acilmak uzere olan) aciklama; ayni anda tek bir tane olur.
#[derive(Clone, Copy)]
struct Info {
    id: Id,
    since: f64,
    pinned: bool,
    /// Simgenin son cizildigi kare; sekme degisince aciklama kendiliginden kapanir.
    pass: u64,
}

/// Kucuk "i" simgesi. Aciklama 1 saniye uzerinde durunca ya da tiklayinca acilir;
/// tiklanarak acilan, baska bir yere tiklanana kadar kalir.
fn info_at(ui: &Ui, center: Pos2, name: &str, text: &str) {
    const DELAY: f64 = 1.0;
    let rect = Rect::from_center_size(center, vec2(22.0, 22.0));
    let id = ui.id().with(("info", name));
    let response = ui.interact(rect, id, Sense::click());
    let label = tr!("{name}: açıklama", "{name}: description");
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &label));

    let ctx = ui.ctx();
    let slot = Id::new("look-info");
    let (pass, now) = (ctx.cumulative_pass_nr(), ctx.input(|i| i.time));
    let mut state = ctx
        .data(|d| d.get_temp::<Info>(slot))
        .filter(|s| s.id == id && s.pass + 1 >= pass)
        .unwrap_or(Info {
            id,
            since: now,
            pinned: false,
            pass,
        });
    if response.clicked() {
        state.pinned = !state.pinned;
        // Tiklayip kapatinca, fare hala ustunde diye yeniden acilmasin.
        state.since = f64::INFINITY;
    } else if ctx.input(|i| {
        i.key_pressed(egui::Key::Escape) || i.pointer.any_click() && !response.contains_pointer()
    }) {
        state.pinned = false;
    }

    let lit = state.pinned || response.hovered();
    let color = if lit { ACCENT } else { white(0.5) };
    let p = ui.painter();
    p.text(
        center,
        Align2::CENTER_CENTER,
        icon::INFO,
        icons(13.0),
        color,
    );
    focus_ring(ui, &response, rect, 11.0);
    if !lit {
        return;
    }
    state.pass = pass;
    ctx.data_mut(|d| d.insert_temp(slot, state));
    let left = state.since + DELAY - now;
    if !state.pinned && left > 0.0 {
        if left.is_finite() {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
        }
        return;
    }
    egui::Area::new(id.with("popup"))
        .order(egui::Order::Tooltip)
        .fixed_pos(pos2(rect.left() - 6.0, rect.bottom() + 4.0))
        .interactable(false)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(Color32::from_rgb(0x2C, 0x2C, 0x31))
                .stroke(Stroke::new(1.0_f32, white(0.14)))
                .corner_radius(8)
                .inner_margin(egui::Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.set_max_width(340.0);
                    ui.add(egui::Label::new(RichText::new(text).size(13.0)).wrap());
                });
        });
}

// ---- Ac/kapat kartlari ----

pub struct Tile {
    pub name: String,
    /// "i" simgesinin arkasindaki aciklama; bossa simge cizilmez.
    pub info: String,
    /// Adin altinda turuncu yazilan kisa uyari.
    pub tag: String,
    pub on: bool,
    pub enabled: bool,
    /// Anahtar yerine tek secimlik daire cizer.
    pub radio: bool,
}

/// Bir kartin yazilari: ad, uyari ve bunlara yeten kart yuksekligi.
struct Text {
    name: Arc<Galley>,
    tag: Option<Arc<Galley>>,
    height: f32,
}

impl Tile {
    pub fn switch(name: &str, info: &str, on: bool) -> Self {
        Tile {
            name: name.into(),
            info: info.into(),
            tag: String::new(),
            on,
            enabled: true,
            radio: false,
        }
    }

    /// `control`: sagdaki denetimin genisligi.
    fn layout(&self, ui: &Ui, width: f32, control: f32) -> Text {
        let k = if self.enabled { 1.0 } else { 0.4 };
        let wrap = width - 32.0 - control - 16.0;
        let put = |text: &str, size, color, wrap| {
            let font = FontId::proportional(size);
            ui.painter().layout(text.into(), font, color, wrap)
        };
        let room = if self.info.is_empty() { 0.0 } else { 26.0 };
        let name = put(&self.name, 14.0, white(0.95 * k), wrap - room);
        let tag =
            (!self.tag.is_empty()).then(|| put(&self.tag, 12.0, ORANGE.gamma_multiply(k), wrap));
        let text = name.size().y + tag.as_ref().map_or(0.0, |t| t.size().y + 2.0);
        Text {
            name,
            tag,
            height: (text + 24.0).max(50.0),
        }
    }

    /// Kartin yazilarini ve bilgi simgesini cizer. Simge kartin kendisinden
    /// sonra eklenir ki ona tiklamak anahtari cevirmesin.
    fn draw_text(&self, ui: &Ui, rect: Rect, text: Text) {
        let left = rect.left() + 16.0;
        let name_height = text.name.size().y;
        let tag_height = text.tag.as_ref().map_or(0.0, |t| t.size().y + 2.0);
        let top = rect.center().y - (name_height + tag_height) / 2.0;
        let last = text.name.rows.last().map_or(Rect::ZERO, |r| r.rect);
        let at = pos2(left + last.right() + 15.0, top + last.center().y + 1.0);
        let p = ui.painter();
        p.galley(pos2(left, top), text.name, Color32::WHITE);
        if let Some(tag) = text.tag {
            p.galley(pos2(left, top + name_height + 2.0), tag, Color32::WHITE);
        }
        if !self.info.is_empty() {
            info_at(ui, at, &self.name, &self.info);
        }
    }
}

fn tile_back(ui: &Ui, rect: Rect, hover: bool) {
    ui.painter().rect(
        rect,
        8.0,
        white(if hover { 0.08 } else { 0.045 }),
        Stroke::new(1.0_f32, white(0.07)),
        StrokeKind::Inside,
    );
}

/// Kartlari dizer, yer varsa iki sutun. Kartin tamami tiklanabilir; tiklanan
/// kartin sirasini dondurur.
pub fn tiles(ui: &mut Ui, items: &[Tile]) -> Option<usize> {
    let full = ui.available_width();
    let columns = if full >= PAIR_MIN { 2 } else { 1 };
    let mut clicked = None;
    for (row, pair) in items.chunks(columns).enumerate() {
        let width = (full - GAP * (pair.len() - 1) as f32) / pair.len() as f32;
        let texts: Vec<_> = pair.iter().map(|t| t.layout(ui, width, 34.0)).collect();
        let height = texts.iter().map(|t| t.height).fold(0.0, f32::max);
        let (area, _) = ui.allocate_exact_size(vec2(full, height), Sense::hover());
        if !ui.is_rect_visible(area) {
            continue;
        }
        for (i, (tile, text)) in pair.iter().zip(texts).enumerate() {
            let min = pos2(area.left() + (width + GAP) * i as f32, area.top());
            let rect = Rect::from_min_size(min, vec2(width, height));
            if tile_at(ui, rect, tile, text) {
                clicked = Some(row * columns + i);
            }
        }
    }
    clicked
}

/// Tek bir ayarin anahtar karti.
pub fn switch(ui: &mut Ui, on: &mut bool, name: &str, info: &str) {
    if tiles(ui, &[Tile::switch(name, info, *on)]).is_some() {
        *on = !*on;
    }
}

/// Sagda bolumlu secici olan tam genislikte kart; tiklanan secenegi dondurur.
pub fn choice(ui: &mut Ui, tile: &Tile, options: &[&str], selected: usize) -> Option<usize> {
    const EACH: f32 = 74.0;
    let control = EACH * options.len() as f32;
    let width = ui.available_width();
    let text = tile.layout(ui, width, control);
    let (rect, _) = ui.allocate_exact_size(vec2(width, text.height), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return None;
    }
    tile_back(ui, rect, false);
    tile.draw_text(ui, rect, text);
    let min = pos2(rect.right() - 12.0 - control, rect.center().y - 16.0);
    let at = Rect::from_min_size(min, vec2(control, 32.0));
    let builder = egui::UiBuilder::new().max_rect(at).id_salt(&tile.name);
    // scope_builder imleci kartin icine geri ceker, sonraki kart ustune biner.
    segments(&mut ui.new_child(builder), options, Some(selected), EACH)
}

fn tile_at(ui: &Ui, rect: Rect, tile: &Tile, text: Text) -> bool {
    let sense = if tile.enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui.interact(rect, ui.id().with(("tile", &tile.name)), sense);
    let enabled = tile.enabled && ui.is_enabled();
    let kind = if tile.radio {
        WidgetType::RadioButton
    } else {
        WidgetType::Checkbox
    };
    response.widget_info(|| WidgetInfo::selected(kind, enabled, tile.on, &tile.name));

    let hover = enabled && response.hovered();
    tile_back(ui, rect, hover);
    tile.draw_text(ui, rect, text);

    let p = ui.painter();
    let k = if tile.enabled { 1.0 } else { 0.35 };
    let t = ui.ctx().animate_bool_responsive(response.id, tile.on);
    let right = rect.right() - 16.0;
    let y = rect.center().y;
    if tile.radio {
        let c = pos2(right - 9.0, y);
        p.circle_stroke(c, 8.5, Stroke::new(1.0_f32, white(0.35 * (1.0 - t))));
        p.circle_filled(c, 9.0 * t, ACCENT);
        p.circle_filled(c, 4.0 * t, INK);
    } else {
        let track = Rect::from_center_size(pos2(right - 17.0, y), vec2(34.0, 18.0));
        let edge = Stroke::new(1.0_f32, white(0.35 * (1.0 - t) * k));
        p.rect(track, 9.0, white(0.05 * k), edge, StrokeKind::Inside);
        p.rect_filled(track, 9.0, ACCENT.gamma_multiply(t * k));
        let knob = pos2(track.left() + 9.0 + 16.0 * t, y);
        let color = white(0.7 * k).lerp_to_gamma(INK, t);
        p.circle_filled(knob, if hover { 6.0 } else { 5.0 }, color);
    }
    focus_ring(ui, &response, rect, 8.0);
    response.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEWS: &str = "Haber uygulaması";

    /// Pencere acmadan bir kare cizer; aciklama ekranda mi dondurur.
    fn frame(ctx: &egui::Context, time: f64, events: Vec<egui::Event>) -> bool {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(600.0, 400.0))),
            time: Some(time),
            events,
            ..Default::default()
        };
        let out = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                info_at(ui, pos2(100.0, 100.0), "Haberler", NEWS);
            });
        });
        out.shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == NEWS))
    }

    fn context() -> egui::Context {
        let ctx = egui::Context::default();
        install(&ctx);
        frame(&ctx, 0.0, vec![]);
        ctx
    }

    fn move_to(x: f32) -> Vec<egui::Event> {
        vec![egui::Event::PointerMoved(pos2(x, 100.0))]
    }

    fn click(x: f32, pressed: bool) -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(pos2(x, 100.0)),
            egui::Event::PointerButton {
                pos: pos2(x, 100.0),
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            },
        ]
    }

    #[test]
    fn info_opens_after_one_second_of_hover() {
        let ctx = context();
        let mut opened = None;
        for i in 1..=20 {
            let t = f64::from(i) * 0.1;
            let events = if i == 1 { move_to(100.0) } else { vec![] };
            // Area ilk karede gorunmez boyut olcer; 0.1 sn pay var.
            if frame(&ctx, t, events) && opened.is_none() {
                opened = Some(t);
            }
        }
        let opened = opened.expect("aciklama hic acilmadi");
        assert!((1.05..=1.35).contains(&opened), "{opened}");
        frame(&ctx, 2.1, move_to(400.0));
        assert!(!frame(&ctx, 2.2, vec![]));
    }

    #[test]
    fn info_opens_on_click_and_closes_on_click_elsewhere() {
        let ctx = context();
        frame(&ctx, 0.1, click(100.0, true));
        frame(&ctx, 0.2, click(100.0, false));
        frame(&ctx, 0.3, vec![]);
        assert!(frame(&ctx, 0.4, vec![]));
        // Fare uzaklasinca tiklanan aciklama acik kalir.
        frame(&ctx, 0.5, move_to(400.0));
        assert!(frame(&ctx, 0.6, vec![]));
        frame(&ctx, 0.7, click(400.0, true));
        frame(&ctx, 0.8, click(400.0, false));
        assert!(!frame(&ctx, 0.9, vec![]));
    }
}
