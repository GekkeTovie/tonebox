use super::*;

const CONTROL_BTN: f32 = 32.0;
const CONTROL_GAP: f32 = 8.0;
const CONTROL_GAP_TIGHT: f32 = 4.0;
const EXTRAS_GAP: f32 = 14.0;
const EXTRAS_GAP_TIGHT: f32 = 8.0;
const VOLUME_W: f32 = 93.0;
const VOLUME_W_MIN: f32 = 36.0;

/// How much room the controls right of the play button need.
fn controls_right_extent(lyrics: bool, spacing: f32, extras_gap: f32) -> f32 {
    let base = CONTROL_BTN / 2.0 + spacing + CONTROL_BTN + spacing + CONTROL_BTN;
    if lyrics { base + extras_gap + CONTROL_BTN } else { base }
}

#[derive(Clone, Copy, Debug)]
struct BarFit {
    spacing: f32,
    extras_gap: f32,
    volume_w: f32,
    right_extent: f32,
}

/// Play is anchored on the centre; the controls beside it may tighten and the volume bar may
/// shorten when the window is narrow, so the transport stays centred without touching the right group.
fn bar_fit(rect: Rect, cx: f32, lyrics: bool, fad: bool) -> BarFit {
    let fixed_right = 237.0 + if fad { 36.0 } else { 0.0 };
    let room = (rect.right() - 8.0 - fixed_right) - cx;
    let mut spacing = CONTROL_GAP;
    let mut extras_gap = EXTRAS_GAP;
    let mut extent = controls_right_extent(lyrics, spacing, extras_gap);
    if room < extent + 4.0 {
        spacing = CONTROL_GAP_TIGHT;
        extras_gap = EXTRAS_GAP_TIGHT;
        extent = controls_right_extent(lyrics, spacing, extras_gap);
    }
    let squeeze = (extent + 2.0 - room).max(0.0);
    let volume_w = (VOLUME_W - squeeze).max(VOLUME_W_MIN);
    BarFit { spacing, extras_gap, volume_w, right_extent: extent }
}

impl TonApp {
    // ------------------------------------------------------------- player bar
    pub(super) fn player_bar(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect();
        let sienna = self.broad_transport_type();
        let family=self.catalog_family();
        let top=rect.top();
        match family {
            "SharkBlue"=> { ui.painter().rect_filled(rect.shrink(4.),8,self.c("player")); }
            "Matte"=> { ui.painter().rect_filled(rect,0,self.c("player"));ui.painter().line_segment([rect.left_top(),rect.right_top()],Stroke::new(2.,self.theme_role("player-border","border-inactive"))); }
            "Onepunch"=> { ui.painter().rect_filled(rect,CornerRadius {nw:15,ne:15,sw:0,se:0},self.theme_role("sec-player","player")); }
            _=>{}
        }
        let top_seek=family=="Dreary";
        let text = self.c("text");
        let sub = self.c("subtext");
        // The two small lines sit at the bottom edge, where a theme zoom of 0.9 drew 12 pt as 10.8
        // px between two pixel rows: thin and washed out. Whole device pixels, one step lighter.
        let ppp = ui.ctx().pixels_per_point();
        let faint = mix(text, sub, 0.35);
        let enabled = self.conn == Conn::Connected && self.have_state;
        let st = self.state.clone();
        let left_w = (rect.width() * 0.3).min(380.0);
        // Left: cover, title, artists, like.
        let left = Rect::from_min_size(rect.min + vec2(8.0, 0.0), vec2(left_w, rect.height()));
        let hide_cover=self.expressive_kind()==Some(crate::themes::expressive::Kind::Text);
        let img = Rect::from_min_size(pos2(left.left(), left.center().y - 28.0), Vec2::splat(56.0));
        let p = ui.painter().clone();
        if self.have_state {
            if st.ad {
                p.rect_filled(img, 4.0, self.c("card"));
                p.text(img.center(), Align2::CENTER_CENTER, "AD", bold(13.0), sub);
            } else if !hide_cover {
                if self.drastic_skin()==Some(crate::themes::drastic::Skin::Turntable) {self.vinyl_slot(ui,img,&st.img);} else {self.cov(&p, img, &st.img, 4.0, false);}
            }
            let tx = if hide_cover {left.left()+14.0}else{img.right()+14.0};
            let tw = left.right() - tx - 44.0;
            let title = if st.ad { "Advertisement".to_string() } else { st.name.clone() };
            let tr = text_clip(&p, pos2(tx, left.center().y - 1.0), Align2::LEFT_BOTTOM, &title, regular(if sienna {20.0} else {14.0}), text, tw);
            // The cover and the title can be dragged onto a playlist, as in Spotify.
            let playing = Track::playing(&st);
            // The whole song block (cover, title, artists, like, empty space) shares one song menu.
            // The container response is kept and gets the menu after the child widgets below, so
            // no clickable child (or the like button's tooltip) can swallow the right-click.
            let np_menu = (!st.ad && (st.uri.starts_with("spotify:track:") || st.uri.starts_with("spotify:episode:"))).then(|| {
                let info = Rect::from_min_size(left.min, vec2(left_w, rect.height()));
                ui.interact(info, ui.scope_id().with("np-info"), Sense::hover())
            });
            let cover_resp = ui.interact(img, ui.scope_id().with("np-cover"), if st.ad { Sense::hover() } else { Sense::click_and_drag() });
            let title_resp = ui.interact(tr, ui.scope_id().with("np-title"), if st.ad { Sense::click() } else { Sense::click_and_drag() });
            if !st.ad {
                self.drag_song(&cover_resp, &playing);
                self.drag_song(&title_resp, &playing);
                if cover_resp.clicked() && !st.album.uri.is_empty() {
                    self.go(Route::Open(st.album.uri.clone()));
                }
            }
            if title_resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !st.album.uri.is_empty() && !st.ad {
                self.go(Route::Open(st.album.uri.clone()));
            }
            let line = if st.ad { "Spotify ad – plays in full".to_string() } else { artists_line(&st) };
            let ar = text_clip(&p, pos2(tx, pixel_y(left.center().y + 3.0, ppp)), Align2::LEFT_TOP, &line, if sienna { regular(15.) } else { mono(crisp_size(13.0, ppp)) }, faint, tw);
            if let Some(a) = st.artists.iter().find(|a| !a.uri.is_empty()) {
                let r = ui.interact(ar, ui.scope_id().with("np-artist"), Sense::click());
                if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !st.ad {
                    self.go(Route::Open(a.uri.clone()));
                }
            }
            if !st.ad {
                let hx = (tr.right().max(ar.right()) + 12.0).min(left.right() - 32.0);
                let hr = Rect::from_center_size(pos2(hx + 14.0, left.center().y), Vec2::splat(28.0));
                let resp = ui.interact(hr, ui.scope_id().with("np-heart"), Sense::click());
                let col = if st.heart { self.c("accent") } else if resp.hovered() { text } else { sub };
                if st.heart {
                    p.circle_filled(hr.center(), 8.5, col);
                    icons::paint(&p, Rect::from_center_size(hr.center(), Vec2::splat(11.0)), Icon::Check, on(col));
                } else {
                    p.circle_stroke(hr.center(), 8.0, Stroke::new(1.5, col));
                    icons::paint(&p, Rect::from_center_size(hr.center(), Vec2::splat(9.0)), Icon::Plus, col);
                }
                let resp = resp.on_hover_text(if st.heart { "Liked · choose playlists" } else { "Save to Liked Songs" });
                if resp.clicked() && !st.heart {
                    self.control("heart", json!(null));
                    // The same confirmation the playlist menu and the other save actions show.
                    self.notify("Added to Liked Songs");
                }
                // Once the song is in Liked Songs the check opens the playlist menu instead of
                // taking it straight out. The menu closes with the pointer outside, so several
                // playlists can be picked before it closes. A song change closes it, so the rows
                // never switch to another song without the person seeing it.
                if st.heart {
                    let popup_id = egui::Popup::default_response_id(&resp);
                    if self.playlist_check.as_ref().is_some_and(|c| c.uri != st.uri) {
                        self.playlist_check = None;
                        egui::Popup::close_id(ui.ctx(), popup_id);
                    }
                    let popup = egui::Popup::menu(&resp)
                        .align(egui::RectAlign::TOP_START)
                        .gap(6.0)
                        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
                    if popup.show(|ui| self.playlist_check_menu(ui, &st.uri, &st.name)).is_none() {
                        self.playlist_check = None;
                    }
                } else if self.playlist_check.is_some() {
                    self.playlist_check = None;
                }
            }
            if let Some(np_resp) = &np_menu {
                self.song_context_menu(np_resp, &playing, "");
            }
        } else {
            p.rect_filled(img, 4.0, self.c("card"));
            text_clip(&p, pos2(img.right() + 14.0, left.center().y), Align2::LEFT_CENTER, "Nothing playing", regular(14.0), sub, left_w - 80.0);
        }

        // Centre: controls and progress. The play button is anchored on the scrubber midpoint;
        // shuffle and previous sit to its left, the rest to its right.
        let cw = (rect.width() * 0.4).clamp(320.0, 722.0);
        let center = Rect::from_center_size(rect.center(), vec2(cw, rect.height()));
        let cx = center.center().x;
        let cy = center.top() + 24.0;
        let lyrics_on = crate::lyrics::visible(crate::lyrics::extension_on(&self.setup), self.info.as_ref().is_some_and(|i| crate::lyrics::premium(&i.product)));
        let fad_on = fullscreen::icon_visible(&self.setup);
        let fit = bar_fit(rect, cx, lyrics_on, fad_on);
        let left_group = Rect::from_min_size(pos2(cx - 16.0 - fit.spacing - (CONTROL_BTN * 2.0 + fit.spacing), cy - 16.0), vec2(CONTROL_BTN * 2.0 + fit.spacing, 32.0));
        ui.scope_builder(UiBuilder::new().max_rect(left_group).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
            ui.spacing_mut().item_spacing.x = fit.spacing;
            let ad = st.ad;
            let sh_col = if st.shuffle { self.c("accent") } else { sub };
            let r = icon_button(ui, Icon::Shuffle, 32.0, 0.5, sh_col, if st.shuffle { self.c("accent-active") } else { text }, enabled && !ad);
            if st.shuffle {
                ui.painter().circle_filled(r.rect.center_bottom() + vec2(0.0, -2.0), 2.0, sh_col);
            }
            if r.on_hover_text(if st.shuffle { "Disable shuffle" } else { "Enable shuffle" }).clicked() {
                self.control("shuffle", json!(null));
            }
            if icon_button(ui, Icon::Prev, 32.0, 0.5, sub, text, enabled && st.can_prev && !ad).on_hover_text("Previous").clicked() {
                self.control("prev", json!(null));
            }
        });
        let play_rect = Rect::from_center_size(pos2(cx, cy), Vec2::splat(CONTROL_BTN));
        ui.scope_builder(UiBuilder::new().max_rect(play_rect).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let (pr, presp) = ui.allocate_exact_size(Vec2::splat(32.0), if enabled { Sense::click() } else { Sense::hover() });
            let fill = if presp.hovered() { mix(text, Color32::WHITE, 0.3) } else { text };
            if !sienna { ui.painter().circle_filled(pr.center(), if presp.hovered() { 16.5 } else { 16.0 }, if enabled { fill } else { with_alpha(text, 0.4) }); }
            icons::paint(ui.painter(), Rect::from_center_size(pr.center() + vec2(if st.playing { 0.0 } else { 1.0 }, 0.0), Vec2::splat(if sienna {28.0} else {14.0})), if st.playing { Icon::Pause } else { Icon::Play }, if sienna {if enabled {sub} else {with_alpha(sub,0.4)}} else {on(text)});
            if presp.on_hover_text(if st.playing { "Pause" } else { "Play" }).clicked() {
                self.state.playing = !self.state.playing;
                self.state.pos = self.progress_ms();
                self.state_at = Instant::now();
                self.control("toggle", json!(null));
            }
        });
        let right_group = Rect::from_min_size(pos2(cx + 16.0 + fit.spacing, cy - 16.0), vec2((fit.right_extent - 16.0 - fit.spacing).max(0.0), 32.0));
        ui.scope_builder(UiBuilder::new().max_rect(right_group).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
            ui.spacing_mut().item_spacing.x = fit.spacing;
            let ad = st.ad;
            if icon_button(ui, Icon::Next, 32.0, 0.5, sub, text, enabled && st.can_next && !ad).on_hover_text("Next").clicked() {
                self.control("next", json!(null));
            }
            let rep_col = if st.repeat > 0 { self.c("accent") } else { sub };
            let r = icon_button(ui, if st.repeat == 2 { Icon::RepeatOne } else { Icon::Repeat }, 32.0, 0.5, rep_col, text, enabled && !ad);
            if st.repeat > 0 {
                ui.painter().circle_filled(r.rect.center_bottom() + vec2(0.0, -2.0), 2.0, rep_col);
            }
            if r.on_hover_text(match st.repeat { 0 => "Enable repeat", 1 => "Enable repeat one", _ => "Disable repeat" }).clicked() {
                self.control("repeat", json!(null));
            }

            // Lyrics sits right after the transport buttons, in the same row, so it is in view next
            // to the play controls. The device button lives only on the right side of the bar, beside
            // Now playing view and Queue. The lyrics button exists only while Spotify can show lyrics:
            // an extension is on, or the account is Premium.
            ui.add_space((fit.extras_gap - fit.spacing).max(0.0));
            if lyrics_on {
                let mic = icon_button(ui, Icon::Mic, 32.0, 0.5, if self.route == Route::Lyrics { self.c("accent") } else { sub }, text, true)
                    .on_hover_text("Lyrics of the song that plays");
                if mic.clicked() {
                    self.read_lyrics();
                }
            }
        });
        let prog_y = if top_seek {top+4.0} else {center.top()+54.0};
        let pos = self.progress_ms();
        let shown = self.seek_drag.map(|f| f as f64 * st.dur).unwrap_or(pos);
        let p = ui.painter().clone();
        let ek=self.expressive_kind();let ziro=ek==Some(crate::themes::expressive::Kind::Ziro);
        if !top_seek {p.text(pos2(if ziro {center.center().x-6.}else{center.left()+36.}, pixel_y(prog_y, ppp)), Align2::RIGHT_CENTER, fmt_ms(shown), if sienna {regular(15.)} else {mono(crisp_size(13.0, ppp))}, faint);
        p.text(pos2(if ziro {center.center().x+6.}else{center.right()-36.}, pixel_y(prog_y, ppp)), Align2::LEFT_CENTER, fmt_ms(st.dur), if sienna {regular(15.)} else {mono(crisp_size(13.0, ppp))}, faint);
        }
        let bar_rect = if top_seek {Rect::from_center_size(pos2(rect.center().x,prog_y), vec2(rect.width(),8.0))}else{expressive::seek_rect(ek,Rect::from_center_size(pos2(center.center().x, prog_y), vec2(cw - 96.0, 16.0)), rect)};
        self.bar_width = bar_rect.width();
        ui.scope_builder(UiBuilder::new().max_rect(bar_rect), |ui| {
            let frac = if st.dur > 0.0 { (shown / st.dur) as f32 } else { 0.0 };
            let (resp,f)=if ek.is_some(){expressive::seek_widget(ui,bar_rect.width(),frac,with_alpha(sub,0.3),text,self.c("accent"),text,enabled && st.can_seek && !st.ad,ek)}else{crate::ui_kit::slider_bar_height(ui, bar_rect.width(), frac, with_alpha(sub, 0.3), if sienna {self.c("button")} else {text}, self.c("accent"), text, enabled && st.can_seek && !st.ad, if sienna {5.} else {4.})};
            if let Some(f) = f {
                self.seek_drag = Some(f);
            }
            if resp.drag_stopped() || resp.clicked() {
                if let Some(f) = self.seek_drag.take() {
                    let ms = f as f64 * st.dur;
                    self.state.pos = ms;
                    self.state_at = Instant::now();
                    self.control("seek", json!(ms as i64));
                }
            }
        });

        // The A–B loop on the progress line: the part that repeats, in the accent colour.
        if let Some((a, b)) = self.ab.fractions(st.dur) {
            let p = ui.painter();
            let l = bar_rect.left() + bar_rect.width() * a;
            let r = (bar_rect.left() + bar_rect.width() * b).max(l + 2.0);
            let mark = Rect::from_min_max(pos2(l, bar_rect.center().y - 5.0), pos2(r, bar_rect.center().y + 5.0));
            p.rect_filled(mark, 2.0, with_alpha(self.c("accent"), 0.3));
            for x in [l, r] {
                p.line_segment([pos2(x, bar_rect.center().y - 7.0), pos2(x, bar_rect.center().y + 7.0)], Stroke::new(2.0, self.c("accent")));
            }
        }

        // Right: device, now playing view, queue, volume. The lyrics button is in the middle row
        // with the transport buttons.
        let right = Rect::from_min_max(pos2(rect.right() - 336.0, rect.top()), pos2(rect.right() - 8.0, rect.bottom()));
        ui.scope_builder(UiBuilder::new().max_rect(right).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            // Full App Display: the button sits at the far right, right of the volume bar, and it
            // exists only while its extension is on.
            if fad_on {
                let open = self.fullscreen_open;
                let r = icon_button(ui, if open { Icon::Collapse } else { Icon::Expand }, 32.0, 0.5, if open { self.c("accent") } else { sub }, text, true);
                if r.on_hover_text(if open { "Leave the full screen (Escape)" } else { "Full screen" }).clicked() {
                    self.fullscreen_open = !open;
                    crate::logger::info(if open { "full screen: closed" } else { "full screen: opened" });
                }
            }
            let vol = self.vol_drag.map(|(v, _)| v as f64).unwrap_or(st.vol);
            let (resp, f) = slider_bar(ui, fit.volume_w, vol as f32, with_alpha(sub, 0.3), text, self.c("accent"), text, enabled);
            // Scrolling over the volume bar (or its speaker button) turns it up or down.
            let wheel_zone = resp.rect.expand2(vec2(40.0, 12.0));
            if enabled && self.vol_drag.is_none() && ui.rect_contains_pointer(wheel_zone) {
                // Mouse-wheel notches (lines), or a touchpad's points, upward = louder.
                let dy: f32 = ui.ctx().input(|i| i.raw.events.iter().map(|e| match e {
                    egui::Event::MouseWheel { unit, delta, .. } => match unit {
                        egui::MouseWheelUnit::Line => delta.y,
                        egui::MouseWheelUnit::Point => delta.y / 50.0,
                        egui::MouseWheelUnit::Page => delta.y * 3.0,
                    },
                    _ => 0.0,
                }).sum());
                if dy != 0.0 {
                    let step = dy.clamp(-3.0, 3.0) * VOLUME_WHEEL_STEP;
                    let v = (self.state.vol + step as f64).clamp(0.0, 1.0);
                    self.state.vol = v;
                    self.state_at = Instant::now();
                    self.control("volume", json!(v));
                }
            }
            if let Some(f) = f {
                let send = self.vol_drag.is_none_or(|(_, t)| t.elapsed() > Duration::from_millis(100));
                if send {
                    self.control("volume", json!(f));
                    self.vol_drag = Some((f, Instant::now()));
                } else if let Some(v) = self.vol_drag.as_mut() {
                    v.0 = f;
                }
            }
            if resp.drag_stopped() || resp.clicked() {
                if let Some((v, _)) = self.vol_drag.take() {
                    self.state.vol = v as f64;
                    self.state_at = Instant::now();
                    self.control("volume", json!(v));
                }
            }
            let level = if vol <= 0.0 { 0 } else if vol < 0.34 { 1 } else if vol < 0.67 { 2 } else { 3 };
            if icon_button(ui, Icon::Volume(level), 32.0, 0.5, sub, text, enabled).on_hover_text(if level == 0 { "Unmute" } else { "Mute" }).clicked() {
                let v = if vol > 0.0 { 0.0 } else { 0.5 };
                self.state.vol = v;
                self.control("volume", json!(v));
            }
            let q_on = self.settings.show_npv && self.right_mode == RightMode::Queue;
            let r = icon_button(ui, Icon::Queue, 32.0, 0.5, if q_on { self.c("accent") } else { sub }, text, true);
            if r.on_hover_text("Queue").clicked() {
                if q_on {
                    self.settings.show_npv = false;
                } else {
                    self.settings.show_npv = true;
                    self.right_mode = RightMode::Queue;
                }
                self.save_settings();
            }
            let n_on = self.settings.show_npv && self.right_mode == RightMode::NowPlaying;
            let r = icon_button(ui, Icon::NowPlaying, 32.0, 0.5, if n_on { self.c("accent") } else { sub }, text, true);
            if r.on_hover_text("Now playing view").clicked() {
                if n_on {
                    self.settings.show_npv = false;
                } else {
                    self.settings.show_npv = true;
                    self.right_mode = RightMode::NowPlaying;
                }
                self.save_settings();
            }
            // Devices: the one device button, in the right-hand group beside Now playing view and
            // Queue, as on Spotify's own bar.
            let dev_on = self.devices_open;
            let dev = icon_button(ui, Icon::Device, 32.0, 0.58, if dev_on { self.c("accent") } else { sub }, text, true)
                .on_hover_text("Connect to a device");
            if dev.clicked() {
                self.toggle_devices(dev.rect);
            }
        });
    }

    /// Opens or closes Spotify's device list from the button that was pressed, and puts the panel
    /// above that button.
    fn toggle_devices(&mut self, btn: Rect) {
        self.devices_open = !self.devices_open;
        if self.devices_open {
            self.devices_btn = Some(btn);
            self.devices = None;
            self.devices_msg = None;
            self.devices_at = Instant::now() - Duration::from_secs(10);
            self.bridge.send(Cmd::Devices);
        } else {
            self.devices_btn = None;
        }
    }

    /// The screen-filling view of the song that plays (see fullscreen.rs). It closes on Escape, on
    /// its own close button, and on a second click on the button in the player bar.
    pub(super) fn fullscreen_view(&mut self, ctx: &egui::Context, rect: Rect) {
        if !fullscreen::view_open(self.fullscreen_open, fullscreen::extension_on(&self.setup)) {
            return;
        }
        let pos = self.progress_ms();
        // The colours the backdrop is made of come from the cover that plays, so a new song brings
        // its own colours without a restart. Until the cover is decoded, the theme's own colours
        // take its place.
        let img = self.state.img.clone();
        let tint = self.images.tint(&img).unwrap_or_else(|| [self.pal.get("accent"), self.pal.get("card"), self.pal.get("main")]);
        let t = ctx.input(|i| i.time) as f32;
        let mut actions: Vec<fullscreen::Action> = Vec::new();
        egui::Area::new(egui::Id::unique("tonebox-fullscreen"))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.min)
            .show(ctx, |ui| {
                ui.set_min_size(rect.size());
                let deck=(self.drastic_skin()==Some(crate::themes::drastic::Skin::Turntable)).then(|| if self.still_record(){0.0}else{crate::themes::drastic::record_phase(pos)});
                actions = fullscreen::body(ui, rect, &self.state, pos, &mut self.images, &self.pal, tint, t,deck);
            });
        // The backdrop drifts, so the view keeps drawing while it is open. 25 frames a second is
        // smooth for a slow wash and costs far less than the screen's own rate.
        ctx.request_repaint_after(Duration::from_millis(fullscreen::REPAINT_MS));
        for a in actions {
            match a {
                fullscreen::Action::Toggle => self.control("toggle", json!(null)),
                fullscreen::Action::Next => self.control("next", json!(null)),
                fullscreen::Action::Prev => self.control("prev", json!(null)),
                fullscreen::Action::Heart => self.control("heart", json!(null)),
                fullscreen::Action::Seek(f) => {
                    let ms = f * self.state.dur;
                    self.state.pos = ms;
                    self.state_at = Instant::now();
                    self.control("seek", json!(ms as i64));
                }
                fullscreen::Action::Close => {
                    self.fullscreen_open = false;
                    crate::logger::info("full screen: closed");
                }
            }
        }
    }

    /// Spotify's "Connect to a device" list, above the device button that opened it.
    pub(super) fn device_panel(&mut self, ctx: &egui::Context) {
        if !self.devices_open {
            return;
        }
        let Some(btn) = self.devices_btn else {
            self.devices_open = false;
            return;
        };
        // A fresh list every five seconds while it is open, and never during a transfer.
        if self.devices_at.elapsed() >= Duration::from_secs(5) && self.devices_busy.is_none() {
            self.devices_at = Instant::now();
            self.bridge.send(Cmd::Devices);
        }
        ctx.request_repaint_after(Duration::from_millis(500));

        let text = self.c("text");
        let sub = self.c("subtext");
        let card = self.c("main-elevated");
        let accent = self.c("accent");
        let err = self.c("notification-error");
        let hover = self.c("highlight-elevated");
        let green = Color32::from_rgb(30, 215, 96);
        let w = 340.0;

        let rows = match &self.devices {
            Some(Ok(d)) => d.devices.len().max(1),
            _ => 1,
        };
        let h = 52.0 + 2.0 * 24.0 + rows as f32 * 46.0 + if self.devices_msg.is_some() { 40.0 } else { 0.0 };
        let screen = ctx.content_rect();
        let x = (btn.right() - w).clamp(screen.left() + 8.0, (screen.right() - w - 8.0).max(screen.left() + 8.0));
        let y = (btn.top() - 10.0 - h).max(screen.top() + 8.0);

        let mut pick: Option<(String, String)> = None;
        let mut close = false;
        let area = egui::Area::new(egui::Id::unique("tonebox-devices"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos2(x, y))
            .show(ctx, |ui| {
                Frame::new()
                    .fill(card)
                    .corner_radius(10)
                    .inner_margin(Margin::same(10))
                    .stroke(Stroke::new(1.0, with_alpha(sub, 0.18)))
                    .show(ui, |ui| {
                        ui.set_width(w - 20.0);
                        ui.label(egui::RichText::new("Connect").font(bold(16.0)).color(text));
                        match &self.devices {
                            None => {
                                ui.add_space(10.0);
                                ui.label(egui::RichText::new("Looking for devices…").font(regular(13.0)).color(sub));
                                ui.add_space(10.0);
                            }
                            Some(Err(e)) => {
                                ui.add_space(10.0);
                                ui.add(egui::Label::new(egui::RichText::new(e).font(regular(13.0)).color(err)).wrap());
                                ui.add_space(10.0);
                            }
                            Some(Ok(d)) if d.devices.is_empty() => {
                                ui.add_space(10.0);
                                ui.add(egui::Label::new(egui::RichText::new("No devices found. Make sure Spotify plays somewhere and try again.").font(regular(13.0)).color(sub)).wrap());
                                ui.add_space(10.0);
                            }
                            Some(Ok(d)) => {
                                let here: Vec<&Device> = d.devices.iter().filter(|x| x.local_net || x.local || x.zeroconf).collect();
                                let elsewhere: Vec<&Device> = d.devices.iter().filter(|x| !(x.local_net || x.local || x.zeroconf)).collect();
                                if !here.is_empty() {
                                    device_group(ui, "On this network", sub);
                                    for dev in here {
                                        let busy = self.devices_busy.as_ref().is_some_and(|(id, _)| *id == dev.id);
                                        if device_row(ui, dev, text, sub, hover, green, accent, busy, self.devices_busy.is_none()) {
                                            pick = Some((dev.id.clone(), dev.name.clone()));
                                        }
                                    }
                                }
                                if !elsewhere.is_empty() {
                                    device_group(ui, "On other networks", sub);
                                    for dev in elsewhere {
                                        let busy = self.devices_busy.as_ref().is_some_and(|(id, _)| *id == dev.id);
                                        if device_row(ui, dev, text, sub, hover, green, accent, busy, self.devices_busy.is_none()) {
                                            pick = Some((dev.id.clone(), dev.name.clone()));
                                        }
                                    }
                                }
                            }
                        }
                        if let Some((m, ok)) = &self.devices_msg {
                            ui.add_space(8.0);
                            ui.add(egui::Label::new(egui::RichText::new(m).font(regular(12.0)).color(if *ok { green } else { err })).wrap());
                        }
                    });
            });
        let rect = area.response.rect;
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            close = true;
        }
        if ctx.input(|i| i.pointer.any_pressed()) {
            if let Some(p) = ctx.input(|i| i.pointer.interact_pos()) {
                if !rect.contains(p) && !btn.contains(p) {
                    close = true;
                }
            }
        }
        if let Some((id, name)) = pick {
            if self.devices_busy.is_none() {
                let active = matches!(&self.devices, Some(Ok(d)) if d.devices.iter().any(|x| x.id == id && x.active));
                if active {
                    self.devices_msg = Some((format!("Spotify is already playing on {name}."), true));
                } else {
                    self.devices_busy = Some((id.clone(), name));
                    self.devices_msg = None;
                    self.bridge.send(Cmd::Transfer(id));
                }
            }
        }
        if close {
            self.devices_open = false;
        }
    }

}

/// The icon for a device type, as Spotify names them.
pub(super) fn device_icon(kind: &str) -> Icon {
    match kind {
        "computer" => Icon::Computer,
        "smartphone" | "tablet" => Icon::Phone,
        "tv" | "castvideo" => Icon::Tv,
        _ => Icon::Speaker,
    }
}

/// The word under a device's name.
pub(super) fn device_kind(kind: &str) -> &'static str {
    match kind {
        "computer" => "Computer",
        "smartphone" => "Phone",
        "tablet" => "Tablet",
        "tv" | "castvideo" => "TV",
        "speaker" | "castaudio" | "avr" => "Speaker",
        "game_console" => "Console",
        "automobile" => "Car",
        _ => "Device",
    }
}

pub(super) fn device_group(ui: &mut Ui, label: &str, sub: Color32) {
    ui.add_space(8.0);
    ui.label(egui::RichText::new(label).font(bold(11.0)).color(sub));
    ui.add_space(2.0);
}

/// One row of the device list: icon, name, what it is, a Google Cast badge and a green mark on
/// the device that plays now. Returns true when the row was clicked.
pub(super) fn device_row(ui: &mut Ui, d: &Device, text: Color32, sub: Color32, hover: Color32, green: Color32, accent: Color32, busy: bool, settled: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, 6.0, hover);
    }
    let ic = Rect::from_center_size(pos2(rect.left() + 16.0, rect.center().y), Vec2::splat(20.0));
    icons::paint(p, ic, device_icon(&d.kind), if d.active { green } else { sub });
    let x = rect.left() + 36.0;
    let name_w = (rect.width() - 36.0 - 96.0).max(60.0);
    text_clip(p, pos2(x, rect.center().y - 1.0), Align2::LEFT_BOTTOM, &d.name, regular(14.0), text, name_w);
    let what = if d.model.is_empty() { device_kind(&d.kind).to_string() } else { format!("{} · {}", device_kind(&d.kind), d.model) };
    text_clip(p, pos2(x, rect.center().y + 3.0), Align2::LEFT_TOP, &what, mono(11.0), sub, name_w);
    if d.cast {
        let g = p.layout_no_wrap("Google Cast".to_string(), bold(10.0), accent);
        let br = Rect::from_min_size(pos2(rect.right() - g.size().x - 26.0, rect.center().y - g.size().y / 2.0 - 3.0), g.size() + vec2(12.0, 6.0));
        p.rect_filled(br, 8.0, with_alpha(accent, 0.16));
        p.galley(br.min + vec2(6.0, 3.0), g, accent);
    }
    if busy {
        text_clip(p, pos2(rect.right() - 4.0, rect.center().y), Align2::RIGHT_CENTER, "…", regular(14.0), sub, 24.0);
    } else if d.active && settled {
        // While a transfer is on its way Spotify's own state still names the old device.
        p.circle_filled(pos2(rect.right() - 10.0, rect.center().y), 5.0, green);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collect_texts(shape: &egui::Shape, out: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
            egui::Shape::Vec(v) => {
                for s in v {
                    collect_texts(s, out);
                }
            }
            _ => {}
        }
    }

    #[test]
    fn right_click_on_every_part_of_the_playing_song_opens_the_shared_song_menu() {
        use egui::{Event, PointerButton, Pos2, RawInput};
        let expected = [
            "Play",
            "Play next",
            "Add to queue",
            "Add to playlist",
            "Save to your Liked Songs",
            "Go to album",
            "Go to artist",
            "Copy song link",
        ];
        for (name, rel) in [("cover", vec2(36.0, 0.0)), ("title", vec2(100.0, -6.0)), ("artist", vec2(100.0, 8.0)), ("heart", vec2(164.0, 0.0)), ("empty", vec2(220.0, 0.0))] {
            let ctx = egui::Context::default();
            let mut app = TonApp::test_app(&ctx);
            app.have_state = true;
            app.state = PlayerState {
                uri: "spotify:track:pressure".into(),
                name: "Pressure".into(),
                artists: vec![crate::bridge::Named { name: "MIESS".into(), uri: "spotify:artist:miess".into() }],
                album: crate::bridge::Named { name: "Pressure".into(), uri: "spotify:album:p".into() },
                ..Default::default()
            };
            let mut liked = Collection::default();
            liked.ctx = LIKED.into();
            app.pages.insert(LIKED.into(), PageData::Ready(liked));
            let mut bar = Rect::NOTHING;
            let gap = app.shape().gap;
            let half = (gap / 2.0) as i8;
            let mut time = 0.0;
            let mut frame = |events: Vec<Event>, app: &mut TonApp, bar: &mut Rect| {
                time += 0.1;
                let mut raw = RawInput::default();
                raw.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(1440.0, 900.0)));
                raw.time = Some(time);
                raw.events = events;
                ctx.run_ui(raw, |ui| {
                    egui::Panel::bottom("bar").exact_size(NOW_PLAYING_BAR_HEIGHT + gap).frame(Frame::NONE.inner_margin(Margin { left: half, right: half, top: 0, bottom: half })).show(ui, |ui| {
                        *bar = ui.max_rect();
                        app.player_bar(ui);
                    });
                })
            };
            frame(vec![], &mut app, &mut bar);
            let p = pos2(bar.left() + rel.x, bar.center().y + rel.y);
            for _ in 0..8 {
                frame(vec![Event::PointerMoved(p)], &mut app, &mut bar);
            }
            frame(vec![Event::PointerButton { pos: p, button: PointerButton::Secondary, pressed: true, modifiers: Default::default() }], &mut app, &mut bar);
            frame(
                vec![Event::PointerButton { pos: p, button: PointerButton::Secondary, pressed: false, modifiers: Default::default() }],
                &mut app,
                &mut bar,
            );
            assert!(egui::Popup::is_any_open(&ctx), "{name}: no context menu");
            // The menu content is laid out on the first frame after it opens.
            let out = frame(vec![Event::PointerMoved(p)], &mut app, &mut bar);
            let mut labels = Vec::new();
            for clipped in &out.shapes {
                collect_texts(&clipped.shape, &mut labels);
            }
            for label in expected {
                assert!(labels.iter().any(|l| l == label), "{name}: menu is missing {label:?}; got {labels:?}");
            }
            frame(vec![Event::PointerMoved(p)], &mut app, &mut bar);
            assert!(egui::Popup::is_any_open(&ctx), "{name}: menu closed on the next frame");
        }
    }

    fn liked_bar_app(ctx: &egui::Context, heart: bool) -> TonApp {
        let mut app = TonApp::test_app(ctx);
        app.have_state = true;
        app.state = PlayerState {
            uri: "spotify:track:pressure".into(),
            name: "Pressure".into(),
            heart,
            artists: vec![crate::bridge::Named { name: "MIESS".into(), uri: "spotify:artist:miess".into() }],
            album: crate::bridge::Named { name: "Pressure".into(), uri: "spotify:album:p".into() },
            ..Default::default()
        };
        let mut liked = Collection { ctx: LIKED.into(), ..Default::default() };
        if heart {
            liked.tracks.push(Track { uri: "spotify:track:pressure".into(), ..Default::default() });
        }
        app.pages.insert(LIKED.into(), PageData::Ready(liked));
        app.library = vec![
            Card { kind: "playlist".into(), uri: "spotify:playlist:alpha".into(), name: "Alpha".into(), edit: true, ..Default::default() },
            Card { kind: "playlist".into(), uri: "spotify:playlist:beta".into(), name: "Beta".into(), edit: true, ..Default::default() },
            Card { kind: "playlist".into(), uri: "spotify:playlist:readonly".into(), name: "Read only".into(), edit: false, ..Default::default() },
        ];
        app
    }

    fn collect_text_pos(shape: &egui::Shape, out: &mut Vec<(String, egui::Pos2)>) {
        match shape {
            egui::Shape::Text(t) => {
                let size = t.galley.size();
                out.push((t.galley.text().to_string(), t.pos + vec2(size.x * 0.5, size.y * 0.5)));
            }
            egui::Shape::Vec(v) => {
                for s in v {
                    collect_text_pos(s, out);
                }
            }
            _ => {}
        }
    }

    struct BarHarness {
        ctx: egui::Context,
        app: TonApp,
        bar: Rect,
        time: f64,
    }

    impl BarHarness {
        fn new(ctx: egui::Context, app: TonApp) -> Self {
            Self { ctx, app, bar: Rect::NOTHING, time: 0.0 }
        }

        fn frame(&mut self, events: Vec<egui::Event>) -> egui::FullOutput {
            self.time += 0.1;
            let mut raw = egui::RawInput::default();
            raw.screen_rect = Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1440.0, 900.0)));
            raw.time = Some(self.time);
            raw.events = events;
            let ctx = self.ctx.clone();
            ctx.run_ui(raw, |ui| {
                egui::Panel::bottom("bar").exact_size(NOW_PLAYING_BAR_HEIGHT + 8.0).frame(Frame::NONE).show(ui, |ui| {
                    self.bar = ui.max_rect();
                    self.app.player_bar(ui);
                });
            })
        }

        fn heart(&self) -> egui::Pos2 {
            pos2(self.bar.left() + 164.0, self.bar.center().y)
        }

        fn click(&mut self, p: egui::Pos2) -> egui::FullOutput {
            self.frame(vec![egui::Event::PointerMoved(p)]);
            self.frame(vec![egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() }]);
            self.frame(vec![egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() }]);
            self.frame(vec![egui::Event::PointerMoved(p)])
        }

        fn labels(&self, out: &egui::FullOutput) -> Vec<String> {
            let mut labels = Vec::new();
            for clipped in &out.shapes {
                collect_texts(&clipped.shape, &mut labels);
            }
            labels
        }
    }

    fn bridge_channels(app: &mut TonApp) -> std::sync::mpsc::Receiver<Cmd> {
        let (cmd_tx, cmd_rx) = std::sync::mpsc::channel();
        let (_evt_tx, evt_rx) = std::sync::mpsc::channel();
        app.bridge = Bridge { tx: cmd_tx, rx: evt_rx };
        cmd_rx
    }

    #[test]
    fn plus_in_the_player_bar_still_saves_to_liked_songs_without_opening_a_menu() {
        let ctx = egui::Context::default();
        let app = liked_bar_app(&ctx, false);
        let mut h = BarHarness::new(ctx.clone(), app);
        let cmd_rx = bridge_channels(&mut h.app);
        h.frame(vec![]);
        let p = h.heart();
        for _ in 0..4 {
            h.frame(vec![egui::Event::PointerMoved(p)]);
        }
        let out = h.click(p);
        let sent: Vec<_> = cmd_rx.try_iter().collect();
        assert!(sent.iter().any(|c| matches!(c, Cmd::Control("heart", v) if v.is_null())), "heart not sent: {sent:?}");
        assert_eq!(
            h.app.notice.as_ref().map(|(s, _)| s.as_str()),
            Some("Added to Liked Songs"),
            "the plus must show the same toast as the menu actions"
        );
        assert!(h.app.playlist_check.is_none(), "the plus must not open the playlist menu");
        assert!(!h.labels(&out).iter().any(|l| l == "New playlist"), "the plus must not open a menu");
    }

    #[test]
    fn check_in_liked_songs_opens_the_playlist_menu_and_adds_or_removes_without_closing() {
        let ctx = egui::Context::default();
        let app = liked_bar_app(&ctx, true);
        let mut h = BarHarness::new(ctx.clone(), app);
        let cmd_rx = bridge_channels(&mut h.app);
        h.frame(vec![]);
        let heart = h.heart();
        for _ in 0..4 {
            h.frame(vec![egui::Event::PointerMoved(heart)]);
        }
        let out = h.click(heart);
        assert!(egui::Popup::is_any_open(&ctx), "the check did not open a menu");
        let sent: Vec<_> = cmd_rx.try_iter().collect();
        assert!(
            sent.iter().any(|c| matches!(c, Cmd::PlaylistMembership { uri, playlists } if uri == "spotify:track:pressure" && playlists == &vec!["spotify:playlist:alpha".to_string(), "spotify:playlist:beta".to_string()])),
            "opening the menu did not ask which playlists hold the song: {sent:?}"
        );
        assert!(matches!(h.app.playlist_check.as_ref().map(|c| &c.state), Some(PlaylistCheckState::Loading)));
        assert!(h.labels(&out).iter().any(|l| l == "Checking playlists…"), "loading state not shown");
        let mut hits = HashMap::new();
        hits.insert("spotify:playlist:alpha".to_string(), crate::bridge::PlaylistHit { present: true, uid: "uid-1".into(), ..Default::default() });
        hits.insert("spotify:playlist:beta".to_string(), crate::bridge::PlaylistHit::default());
        h.app.apply_playlist_membership("spotify:track:pressure".into(), vec!["spotify:playlist:alpha".into(), "spotify:playlist:beta".into()], Ok(hits));
        // One frame lets the popup settle on its new height before we read row positions.
        h.frame(vec![egui::Event::PointerMoved(heart)]);
        let out = h.frame(vec![egui::Event::PointerMoved(heart)]);
        let labels = h.labels(&out);
        for label in ["New playlist", "Alpha", "Beta", "Remove from your Liked Songs"] {
            assert!(labels.iter().any(|l| l == label), "menu is missing {label:?}; got {labels:?}");
        }
        assert!(!labels.iter().any(|l| l == "Read only"), "a playlist you cannot edit must not be listed");
        let mut positions = Vec::new();
        for clipped in &out.shapes {
            collect_text_pos(&clipped.shape, &mut positions);
        }
        for (name, playlist, uid, checked) in [("Alpha", "spotify:playlist:alpha", "uid-1", false), ("Beta", "spotify:playlist:beta", "", true)] {
            let p = positions.iter().find(|(t, _)| t == name).map(|(_, p)| *p).unwrap_or_else(|| panic!("{name} was not drawn"));
            let _ = h.click(p);
            assert!(egui::Popup::is_any_open(&ctx), "the menu closed after picking {name}");
            let sent: Vec<_> = cmd_rx.try_iter().collect();
            if uid.is_empty() {
                assert!(
                    sent.iter().any(|c| matches!(c, Cmd::Edit { op: "addTo", arg, .. } if arg["playlist"] == playlist && arg["uris"] == json!(["spotify:track:pressure"]) && arg["check"] == true)),
                    "addTo not sent for {name}: {sent:?}"
                );
            } else {
                assert!(
                    sent.iter().any(|c| matches!(c, Cmd::Edit { op: "removeFrom", arg, .. } if arg["playlist"] == playlist && arg["uri"] == "spotify:track:pressure" && arg["uid"] == uid)),
                    "removeFrom not sent for {name}: {sent:?}"
                );
            }
            assert!(
                sent.iter().any(|c| matches!(c, Cmd::PlaylistMembership { uri, playlists } if uri == "spotify:track:pressure" && playlists == &vec![playlist.to_string()])),
                "membership refresh not requested for {name}: {sent:?}"
            );
            let hit = h.app.playlist_hit("spotify:track:pressure", playlist).expect("menu row state");
            assert_eq!(hit.present, checked, "{name} membership did not update");
            assert!(hit.pending, "{name} row should wait for its fresh answer");
        }
    }

    fn collect_rects(shape: &egui::Shape, out: &mut Vec<egui::epaint::RectShape>) {
        match shape {
            egui::Shape::Rect(r) => out.push(r.clone()),
            egui::Shape::Vec(v) => {
                for s in v {
                    collect_rects(s, out);
                }
            }
            _ => {}
        }
    }

    #[test]
    fn playlist_rows_show_the_cover_and_a_neutral_picture_without_one() {
        let ctx = egui::Context::default();
        let mut app = liked_bar_app(&ctx, true);
        let art = "fixture://local-art";
        app.images.fixture_cover(&ctx, art);
        let art_id = app.images.get(art).expect("fixture cover").0;
        app.library
            .iter_mut()
            .find(|c| c.uri == "spotify:playlist:alpha")
            .expect("Alpha card")
            .img = art.into();
        // Spotify gives many playlists a collage of four covers joined by `|`.
        let mosaic: Vec<String> = (0..4).map(|i| format!("fixture://mosaic-{i}")).collect();
        let mosaic_ids: Vec<egui::TextureId> = mosaic
            .iter()
            .map(|part| {
                app.images.fixture_cover(&ctx, part);
                app.images.get(part).expect("mosaic cover").0
            })
            .collect();
        app.library.push(Card {
            kind: "playlist".into(),
            uri: "spotify:playlist:gamma".into(),
            name: "Gamma".into(),
            img: mosaic.join("|"),
            edit: true,
            ..Default::default()
        });
        let mut h = BarHarness::new(ctx.clone(), app);
        let _cmd_rx = bridge_channels(&mut h.app);
        h.frame(vec![]);
        let heart = h.heart();
        for _ in 0..4 {
            h.frame(vec![egui::Event::PointerMoved(heart)]);
        }
        h.click(heart);
        let mut hits = HashMap::new();
        hits.insert("spotify:playlist:alpha".to_string(), crate::bridge::PlaylistHit::default());
        hits.insert("spotify:playlist:beta".to_string(), crate::bridge::PlaylistHit::default());
        hits.insert("spotify:playlist:gamma".to_string(), crate::bridge::PlaylistHit::default());
        h.app.apply_playlist_membership(
            "spotify:track:pressure".into(),
            vec![
                "spotify:playlist:alpha".into(),
                "spotify:playlist:beta".into(),
                "spotify:playlist:gamma".into(),
            ],
            Ok(hits),
        );
        // Two frames let the popup settle on its new height before the pictures are painted.
        h.frame(vec![egui::Event::PointerMoved(heart)]);
        let out = h.frame(vec![egui::Event::PointerMoved(heart)]);
        let mut rects = Vec::new();
        for clipped in &out.shapes {
            collect_rects(&clipped.shape, &mut rects);
        }
        let pics: Vec<_> = rects
            .iter()
            .filter(|r| {
                (r.rect.width() - 20.0).abs() < 0.6
                    && (r.rect.height() - 20.0).abs() < 0.6
                    && r.corner_radius == egui::CornerRadius::same(4)
            })
            .collect();
        assert_eq!(pics.len(), 2, "each of the two playlists needs a picture: {pics:?}");
        assert_eq!(
            pics.iter().filter(|r| r.brush.as_ref().is_some_and(|b| b.fill_texture_id == art_id)).count(),
            1,
            "Alpha's cover was not drawn"
        );
        assert!(
            pics.iter().any(|r| r.brush.is_none()),
            "Beta has no cover and needs the neutral fallback picture"
        );
        let cells: Vec<_> = rects
            .iter()
            .filter(|r| {
                (r.rect.width() - 10.0).abs() < 0.6 && (r.rect.height() - 10.0).abs() < 0.6
            })
            .collect();
        assert_eq!(cells.len(), 4, "Gamma's collage needs four cover pieces: {cells:?}");
        let drawn: Vec<egui::TextureId> = cells
            .iter()
            .filter_map(|r| r.brush.as_ref().map(|b| b.fill_texture_id))
            .collect();
        assert_eq!(drawn.len(), 4, "every collage piece must show its picture");
        for id in &mosaic_ids {
            assert!(drawn.contains(id), "a collage piece was not drawn");
        }
    }

    #[test]
    fn membership_answers_merge_partial_refreshes_and_ignore_other_songs() {
        let ctx = egui::Context::default();
        let mut app = liked_bar_app(&ctx, true);
        let cmd_rx = bridge_channels(&mut app);
        let lists = app.editable_playlists();
        app.ensure_playlist_check("spotify:track:pressure", &lists);
        let sent: Vec<_> = cmd_rx.try_iter().collect();
        assert!(
            sent.iter().any(|c| matches!(c, Cmd::PlaylistMembership { uri, playlists } if uri == "spotify:track:pressure" && playlists == &vec!["spotify:playlist:alpha".to_string(), "spotify:playlist:beta".to_string()])),
            "no membership request sent: {sent:?}"
        );
        assert!(matches!(app.playlist_check.as_ref().map(|c| &c.state), Some(PlaylistCheckState::Loading)));
        let uri = "spotify:track:pressure".to_string();
        let all = vec!["spotify:playlist:alpha".to_string(), "spotify:playlist:beta".to_string()];
        let mut full = HashMap::new();
        full.insert("spotify:playlist:alpha".to_string(), crate::bridge::PlaylistHit { present: true, uid: "uid-1".into(), ..Default::default() });
        full.insert("spotify:playlist:beta".to_string(), crate::bridge::PlaylistHit::default());
        app.apply_playlist_membership(uri.clone(), all.clone(), Ok(full));
        assert!(app.playlist_hit(&uri, "spotify:playlist:alpha").is_some_and(|h| h.present && h.uid == "uid-1"));
        let mut partial = HashMap::new();
        partial.insert("spotify:playlist:alpha".to_string(), crate::bridge::PlaylistHit::default());
        app.apply_playlist_membership(uri.clone(), vec!["spotify:playlist:alpha".into()], Ok(partial));
        assert!(app.playlist_hit(&uri, "spotify:playlist:alpha").is_some_and(|h| !h.present && !h.pending));
        assert!(app.playlist_hit(&uri, "spotify:playlist:beta").is_some(), "partial refresh dropped another playlist");
        let mut wrong = HashMap::new();
        wrong.insert("spotify:playlist:alpha".to_string(), crate::bridge::PlaylistHit { present: true, uid: "uid-2".into(), ..Default::default() });
        app.apply_playlist_membership("spotify:track:other".into(), all.clone(), Ok(wrong));
        assert!(app.playlist_hit(&uri, "spotify:playlist:alpha").is_some_and(|h| !h.present), "an answer for another song changed the rows");
        app.apply_playlist_membership(uri, all, Err("boom".into()));
        assert!(matches!(app.playlist_check.as_ref().map(|c| &c.state), Some(PlaylistCheckState::Failed)));
    }

    #[test]
    fn a_song_change_closes_the_playlist_menu() {
        let ctx = egui::Context::default();
        let app = liked_bar_app(&ctx, true);
        let mut h = BarHarness::new(ctx.clone(), app);
        let _cmd_rx = bridge_channels(&mut h.app);
        h.frame(vec![]);
        let heart = h.heart();
        for _ in 0..4 {
            h.frame(vec![egui::Event::PointerMoved(heart)]);
        }
        h.click(heart);
        assert!(egui::Popup::is_any_open(&ctx), "the check did not open a menu");
        h.app.state.uri = "spotify:track:other".into();
        h.app.state.name = "Other song".into();
        h.frame(vec![egui::Event::PointerMoved(heart)]);
        assert!(!egui::Popup::is_any_open(&ctx), "the playlist menu stayed open on another song");
        assert!(h.app.playlist_check.is_none());
    }

    #[test]
    fn the_play_button_anchor_keeps_the_controls_inside_at_narrow_widths() {
        for gap in [4.0_f32, 8.0, 12.0, 16.0] {
            for w in [800.0_f32, 900.0, 1024.0, 1440.0] {
                let rect = Rect::from_min_size(pos2(gap / 2.0, 0.0), vec2(w - gap, 80.0));
                let cx = rect.center().x;
                for lyrics in [false, true] {
                    for fad in [false, true] {
                        let fit = bar_fit(rect, cx, lyrics, fad);
                        let right_start = rect.right() - 8.0 - (237.0 + if fad { 36.0 } else { 0.0 }) + (VOLUME_W - fit.volume_w);
                        assert!(cx + fit.right_extent <= right_start + 0.01, "{w} gap {gap} lyrics {lyrics} fad {fad}: controls overlap the right group by {}", cx + fit.right_extent - right_start);
                        assert!(fit.volume_w >= VOLUME_W_MIN);
                    }
                }
            }
        }
    }
}
