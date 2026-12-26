use super::*;

impl TonApp {
    pub(super) fn header_gradient(&self, ui: &Ui, base: Color32, height: f32) {
        if self.port_sky() || self.port_sienna() || matches!(self.catalog_family(),"SharkBlue"|"Dreary"|"Onepunch"|"Blossom") { return; }
        if self.expressive_kind().is_some(){return}
        let rect = ui.max_rect();
        let top = Rect::from_min_size(rect.min, vec2(rect.width(), height));
        let main = self.c("main");
        let c0 = header_top(base, main, self.c("text"), self.c("subtext"));
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(top.left_top(), c0);
        mesh.colored_vertex(top.right_top(), c0);
        mesh.colored_vertex(top.left_bottom(), with_alpha(main, 0.0));
        mesh.colored_vertex(top.right_bottom(), with_alpha(main, 0.0));
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(1, 2, 3);
        ui.painter().with_clip_rect(rect).add(egui::Shape::mesh(mesh));
    }

    pub(super) fn home(&mut self, ui: &mut Ui) {
        let text = self.c("text");
        let _sub = self.c("subtext");
        let glow = self.glow_color().unwrap_or(self.c("accent"));
        self.header_gradient(ui, mix(glow, self.c("main"), 0.55), 320.0);
        egui::ScrollArea::vertical().id_salt("home").auto_shrink([false, false]).show(ui, |ui| {
            let pad = content_pad(ui.available_width());
            self.extra_home(ui);self.expressive_banner(ui);
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                ui.add_space(pad);
                ui.spacing_mut().item_spacing.x = 8.0;
                for (i, l) in ["All", "Music", "Podcasts"].iter().enumerate() {
                    if chip(ui, l, self.home_chip == i as u8, with_alpha(self.c("main-elevated"), 0.8), text, text).clicked() {
                        self.home_chip = i as u8;
                    }
                }
            });
            ui.add_space(16.0);
            // Shortcut grid (eight items, like the original's two rows of four).
            let chip = self.home_chip;
            let mut quick: Vec<Card> = Vec::new();
            if home_kind_visible("collection", chip) {
                quick.push(Card { kind: "collection".into(), uri: "spotify:collection:tracks".into(), name: "Liked Songs".into(), sub: String::new(), img: String::new(), pinned: true, edit: true, own: true, editable: false, custom_img: false });
            }
            quick.extend(self.library.iter().filter(|c| c.kind != "folder" && home_kind_visible(&c.kind, chip)).take(7).cloned());
            if quick.is_empty() {
                ui.horizontal(|ui| {
                    ui.add_space(pad);
                    ui.label(egui::RichText::new("Nothing in Your Library for this filter yet.").font(regular(14.0)).color(self.c("subtext")));
                });
                ui.add_space(8.0);
            }
            let avail = ui.available_width() - pad * 2.0;
            let cols = if avail > 900.0 { 4 } else { 2 };
            let gap = 8.0;
            let tile_w = (avail - gap * (cols as f32 - 1.0)) / cols as f32;
            for chunk in quick.chunks(cols) {
                ui.horizontal(|ui| {
                    ui.add_space(pad);
                    ui.spacing_mut().item_spacing.x = gap;
                    for c in chunk {
                        let (rect, resp) = ui.allocate_exact_size(vec2(tile_w, 64.0), Sense::click());
                        let p = ui.painter().clone();
                        let base = with_alpha(mix(self.c("main-elevated"), text, if resp.hovered() { 0.1 } else { 0.0 }), 0.85);
                        p.rect_filled(rect, 4.0, base);
                        let img = Rect::from_min_size(rect.min, Vec2::splat(64.0));
                        if c.kind == "collection" {
                            liked_cover(&p, img, self.c("accent"), self.c("button-active"));
                        } else {
                            self.cov(&p, img, &c.img, 4.0, false);
                        }
                        let here = self.state.ctx == c.uri;
                        text_clip(&p, pos2(img.right() + 12.0, rect.center().y), Align2::LEFT_CENTER, &c.name, bold(14.0), text, tile_w - 64.0 - 70.0);
                        let pc = pos2(rect.right() - 30.0, rect.center().y);
                        let over = ui.interact(Rect::from_center_size(pc, Vec2::splat(36.0)), ui.scope_id().with(("qp", &c.uri)), Sense::click());
                        if resp.hovered() || over.hovered() || here {
                            play_circle(&p, pc, 32.0, self.c("button"), here && self.state.playing, over.hovered());
                        }
                        if over.clicked() {
                            if here { self.control("toggle", json!(null)) } else { self.play(&c.uri, None) }
                        } else if resp.clicked() {
                            self.go(Route::Open(c.uri.clone()));
                        }
                        let c2 = c.clone();
                        resp.container_context_menu(|ui| self.card_menu(ui, &c2));
                    }
                });
                ui.add_space(gap);
            }
            ui.add_space(24.0);
            let mine: Vec<Card> = self.library.iter().filter(|c| c.kind == "playlist" && home_kind_visible(&c.kind, chip)).cloned().collect();
            let albums: Vec<Card> = self.library.iter().filter(|c| c.kind == "album" && home_kind_visible(&c.kind, chip)).cloned().collect();
            let artists: Vec<Card> = self.library.iter().filter(|c| c.kind == "artist" && home_kind_visible(&c.kind, chip)).cloned().collect();
            let podcasts: Vec<Card> = self.library.iter().filter(|c| (c.kind == "show" || c.kind == "audiobook") && home_kind_visible(&c.kind, chip)).cloned().collect();
            self.shelf(ui, pad, "", "Your playlists", &mine);
            self.shelf(ui, pad, "", "Albums you saved", &albums);
            self.shelf(ui, pad, "", "Artists you follow", &artists);
            self.shelf(ui, pad, "", "Podcasts & audiobooks", &podcasts);
            ui.add_space(32.0);
        });
    }

    pub(super) fn shelf(&mut self, ui: &mut Ui, pad: f32, kicker: &str, title: &str, items: &[Card]) {
        if items.is_empty() {
            return;
        }
        let text = self.c("text");
        let sub = self.c("subtext");
        ui.horizontal(|ui| {
            ui.add_space(pad);
            ui.vertical(|ui| {
                if !kicker.is_empty() {
                    ui.label(egui::RichText::new(kicker).font(regular(13.0)).color(sub));
                }
                ui.label(egui::RichText::new(title).font(bold(24.0)).color(text));
            });
        });
        ui.add_space(8.0);
        let avail = ui.available_width() - pad * 2.0 + 24.0;
        let card_w = 188.0;
        let n = ((avail / card_w).floor() as usize).max(2);
        let w = avail / n as f32;
        ui.horizontal(|ui| {
            ui.add_space(pad - 12.0);
            ui.spacing_mut().item_spacing.x = 0.0;
            for c in items.iter().take(n) {
                self.card(ui, c, w);
            }
        });
        ui.add_space(24.0);
    }

    pub(super) fn card(&mut self, ui: &mut Ui, c: &Card, w: f32) {
        let text = self.c("text");
        let sub = self.c("subtext");
        let (rect, resp) = ui.allocate_exact_size(vec2(w, w + 64.0), Sense::click());
        let p = ui.painter().clone();
        if resp.hovered() {
            p.rect_filled(rect, 6.0, with_alpha(self.c("highlight-elevated"), 0.9));
        }
        let img = Rect::from_min_size(rect.min + vec2(12.0, 12.0), Vec2::splat(w - 24.0));
        self.cov(&p, img, &c.img, 6.0, c.kind == "artist");
        let here = self.state.ctx == c.uri;
        let pc = img.right_bottom() - vec2(30.0, 30.0);
        let over = ui.interact(Rect::from_center_size(pc, Vec2::splat(48.0)), ui.scope_id().with(("cp", &c.uri)), Sense::click());
        if resp.hovered() || over.hovered() || here {
            play_circle(&p, pc, 48.0, self.c("button"), here && self.state.playing, over.hovered());
        }
        let r = text_wrap(&p, pos2(img.left(), img.bottom() + 8.0), &c.name, regular(15.0), text, img.width(), 1);
        text_wrap(&p, pos2(img.left(), r.bottom() + 2.0), &c.sub, regular(13.0), sub, img.width(), 2);
        if over.clicked() {
            if here { self.control("toggle", json!(null)) } else { self.play(&c.uri, None) }
        } else if resp.clicked() {
            self.go(Route::Open(c.uri.clone()));
        }
        let c2 = c.clone();
        resp.container_context_menu(|ui| self.card_menu(ui, &c2));
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_chips_filter_cards_by_kind() {
        for kind in ["playlist", "album", "artist", "collection", "folder"] {
            assert!(home_kind_visible(kind, 0), "All shows {kind}");
            assert!(home_kind_visible(kind, 1), "Music shows {kind}");
            assert!(!home_kind_visible(kind, 2), "Podcasts hides {kind}");
        }
        for kind in ["show", "audiobook"] {
            assert!(home_kind_visible(kind, 0), "All shows {kind}");
            assert!(!home_kind_visible(kind, 1), "Music hides {kind}");
            assert!(home_kind_visible(kind, 2), "Podcasts shows {kind}");
        }
    }

    #[test]
    fn card_share_links_and_embeds_name_the_item() {
        let playlist = Card { kind: "playlist".into(), uri: "spotify:playlist:abc123".into(), name: "Mix".into(), ..Default::default() };
        assert_eq!(card_link(&playlist).as_deref(), Some("https://open.spotify.com/playlist/abc123"));
        let embed = card_embed(&playlist).expect("playlist embed");
        assert!(embed.contains("https://open.spotify.com/embed/playlist/abc123"), "{embed}");
        let artist = Card { kind: "artist".into(), uri: "spotify:artist:xyz".into(), ..Default::default() };
        assert_eq!(card_link(&artist).as_deref(), Some("https://open.spotify.com/artist/xyz"));
        let show = Card { kind: "show".into(), uri: "spotify:show:ep".into(), ..Default::default() };
        assert_eq!(card_link(&show).as_deref(), Some("https://open.spotify.com/show/ep"));
        let liked = Card { kind: "collection".into(), uri: LIKED.into(), ..Default::default() };
        assert!(card_link(&liked).is_none());
        assert!(card_embed(&liked).is_none());
        let folder = Card { kind: "folder".into(), uri: "spotify:folder:f".into(), ..Default::default() };
        assert!(card_link(&folder).is_none());
    }

    #[test]
    fn song_embed_only_accepts_songs_and_episodes() {
        let track = song_embed("spotify:track:0e5YM3VWkSrEy0Jz6AN0X3").expect("track embed");
        assert!(track.contains("https://open.spotify.com/embed/track/0e5YM3VWkSrEy0Jz6AN0X3"), "{track}");
        let episode = song_embed("spotify:episode:abc").expect("episode embed");
        assert!(episode.contains("https://open.spotify.com/embed/episode/abc"), "{episode}");
        assert!(song_embed("spotify:artist:abc").is_none());
        assert!(song_embed("spotify:track:").is_none());
    }
}
