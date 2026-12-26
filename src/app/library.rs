use super::*;

const LIB_SORTS: [(&str, &str); 4] = [
    ("", "Recents"),
    ("added", "Recently added"),
    ("name", "A–Z"),
    ("creator", "Creator"),
];

fn library_sort_key(sort: &str) -> &'static str {
    match sort {
        "added" => "added",
        "name" => "name",
        "creator" => "creator",
        _ => "",
    }
}

fn library_sort_label(sort: &str) -> &'static str {
    let key = library_sort_key(sort);
    LIB_SORTS.iter().find(|(k, _)| *k == key).map(|(_, label)| *label).unwrap_or("Recents")
}

fn is_pinned(c: &Card, local_pinned: &[String]) -> bool {
    c.pinned || local_pinned.iter().any(|u| u == &c.uri)
}

/// Toggle a local pin and return whether it is pinned now.
#[cfg(test)]
fn toggle_pin(local_pinned: &mut Vec<String>, uri: &str) -> bool {
    if let Some(i) = local_pinned.iter().position(|u| u == uri) {
        local_pinned.remove(i);
        false
    } else {
        local_pinned.push(uri.to_string());
        true
    }
}

fn creator_of(c: &Card) -> String {
    c.sub.split(" • ").nth(1).unwrap_or(&c.sub).trim().to_lowercase()
}

/// Filter and sort Your Library rows. Liked Songs stays first, pinned items come before the rest,
/// and the chosen sort applies inside both groups. "Recents" keeps Spotify's own order and
/// "Recently added" reverses it, since the library read is in added order.
fn library_rows(library: &[Card], filter: Option<&str>, query: &str, sort: &str, local_pinned: &[String]) -> Vec<Card> {
    let q = query.trim().to_lowercase();
    let mut rows: Vec<Card> = Vec::new();
    if filter.is_none() || filter == Some("playlist") {
        rows.push(Card { kind: "collection".into(), uri: LIKED.into(), name: "Liked Songs".into(), sub: "Playlist".into(), img: String::new(), pinned: true, edit: true, own: true, editable: false, custom_img: false });
    }
    rows.extend(library.iter().filter(|c| filter.is_none_or(|f| c.kind == f)).cloned());
    rows.retain(|c| q.is_empty() || c.name.to_lowercase().contains(&q) || c.sub.to_lowercase().contains(&q));
    let mut first: Vec<Card> = Vec::new();
    let mut rest: Vec<Card> = Vec::new();
    for c in rows {
        if c.kind == "collection" {
            first.push(c);
        } else {
            rest.push(c);
        }
    }
    match library_sort_key(sort) {
        "added" => rest.reverse(),
        "name" => rest.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.uri.cmp(&b.uri))),
        "creator" => rest.sort_by(|a, b| creator_of(a).cmp(&creator_of(b)).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())).then_with(|| a.uri.cmp(&b.uri))),
        _ => {}
    }
    rest.sort_by(|a, b| is_pinned(b, local_pinned).cmp(&is_pinned(a, local_pinned)));
    first.extend(rest);
    first
}

impl TonApp {
    pub(super) fn sidebar_rows(&self)->Vec<Card> {
        library_rows(&self.library_with_links(),self.lib_filter,&self.lib_query,&self.settings.lib_sort,&[])
    }
    pub(super) fn shortcut_cover(&self,p:&egui::Painter,r:Rect,uri:&str){
        let accent=self.c("accent");
        let base=if uri.ends_with("discover-weekly"){mix(self.c("card"),accent,0.28)}else{self.c("card")};
        p.rect_filled(r,5.,base);
        icons::paint(p,Rect::from_center_size(r.center(),Vec2::splat(r.width()*0.49)),if uri==made_for_you::DISCOVER{Icon::Library}else{Icon::Forward},self.c("text"));
    }
    pub(super) fn sidebar_context_menu(&mut self, ui: &mut Ui, c: &Card) {
        let uri = &c.uri;
        let guarded = self.can_open_without_playlist_action(uri);
        let external = made_for_you::official_shortcut(uri);
        let open_external = external.is_some() && uri != made_for_you::DISCOVER;
        if !guarded && menu_action(ui, Icon::Play, "Play", None, true).clicked() {
            self.play(uri, None);
            ui.close();
        }
        let (icon, label, key) = if open_external {
            (Icon::ExternalLink, "Open on Spotify", menu_key(Key::O))
        } else {
            (Icon::Forward, "Open", None)
        };
        if menu_action(ui, icon, label, key, true).clicked() {
            self.open_sidebar_card(ui.ctx(), uri);
            ui.close();
        }
        if self.is_weekly_sidebar_uri(uri) && menu_action(ui, Icon::Sliders, "Manage weekly source", None, true).clicked() {
            self.mixes.weekly_setup = true;
            self.go(Route::Weekly);
            ui.close();
        }
        if c.kind == "collection" { return; }

        let (icon, label) = if c.pinned { (Icon::Unpin, "Unpin") } else { (Icon::Pin, "Pin") };
        if menu_action(ui, icon, label, menu_key(Key::P), !self.mixes.account.is_empty())
            .on_hover_text("Pin or unpin this item in ToneBox on this device.")
            .clicked()
        {
            if self.toggle_sidebar_pin(c) { self.save_settings(); }
            ui.close();
        }
        ui.separator();
        let playlist = made_for_you::playlist_uri(uri).map(|p| format!("https://open.spotify.com/playlist/{}", &p["spotify:playlist:".len()..]));
        // The unbound Discover shortcut can still open Spotify's official page; the hub's
        // main Open action is already external, so never show it twice.
        let open_url = playlist.as_deref().or_else(|| external.filter(|_| !open_external));
        if let Some(url) = open_url {
            if menu_action(ui, Icon::ExternalLink, "Open on Spotify", menu_key(Key::O), true).clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                ui.close();
            }
        }
        let link = external.map(str::to_owned).or(playlist).or_else(|| {
            (c.kind != "playlist").then(|| card_link(c)).flatten()
        });
        if let Some(link) = link {
            if menu_action(ui, Icon::Link, "Copy link", menu_key(Key::C), true).clicked() {
                ui.ctx().copy_text(link);
                ui.close();
            }
        }
        if c.kind == "playlist" && c.own {
            ui.separator();
            if menu_action(ui, Icon::Image, "Change image", None, true).clicked() {
                self.change_playlist_image(uri);
                ui.close();
            }
            if c.editable && c.custom_img && menu_action(ui, Icon::Close, "Remove photo", None, true).clicked() {
                self.remove_playlist_image(uri);
                ui.close();
            }
            if menu_action(ui, Icon::Edit, "Rename", None, true).clicked() {
                self.rename_playlist = Some((uri.clone(), c.name.clone()));
                ui.close();
            }
            if menu_action(ui, Icon::Trash, "Delete", None, true).clicked() {
                self.delete_playlist = Some((uri.clone(), c.name.clone()));
                ui.close();
            }
        }
        // Never translate a local removal to a write on the provider.
        if !self.provider_library_contains(uri) && c.kind == "playlist" {
            if menu_action(ui, Icon::Minus, "Remove local link", None, true).clicked() {
                self.remove_sidebar_link(uri);
                ui.close();
            }
        } else if !c.own {
            let label = if c.kind == "artist" { "Unfollow" } else { "Remove from Your Library" };
            if menu_action(ui, Icon::Minus, label, None, true).clicked() {
                self.edit("libRemove", json!(uri), format!("Removed {} from Your Library", c.name), &[]);
                ui.close();
            }
        }
    }
    // ------------------------------------------------------------- library panel
    pub(super) fn library_panel(&mut self, ui: &mut Ui) {
        self.flow_side_gradient(ui);
        self.dribbblish_header(ui);
        self.mcloud_sidebar(ui);
        let text = self.c("text");
        let sub = self.c("subtext");
        let card = self.c("main-elevated");
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            let title_w = (ui.available_width() - 36.0).max(110.0);
            let (r, resp) = ui.allocate_exact_size(vec2(title_w, 32.0), Sense::click());
            ui.painter().text(r.left_center(), Align2::LEFT_CENTER, "Your Library", bold(16.0), if resp.hovered() { text } else { mix(text, sub, 0.15) });
            if resp.on_hover_text("Collapse Your Library").clicked() {
                self.settings.show_left = false;
                self.save_settings();
            }
            if icon_button(ui, Icon::Plus, 28.0, 0.5, sub, text, true).on_hover_text("Create playlist").clicked() {
                self.new_playlist = Some((String::new(), vec![]));
            }
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            ui.spacing_mut().item_spacing.x = 8.0;
            for (label, kind) in [("Playlists", "playlist"), ("Albums", "album"), ("Artists", "artist"), ("Podcasts", "show")] {
                if !self.library.iter().any(|c| c.kind == kind) && kind == "show" {
                    continue;
                }
                let sel = self.lib_filter == Some(kind);
                if chip(ui, label, sel, card, text, text).clicked() {
                    self.lib_filter = if sel { None } else { Some(kind) };
                }
            }
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            if self.lib_search_open {
                let r = ui.add(egui::TextEdit::singleline(&mut self.lib_query).hint_text("Search in Your Library").desired_width((ui.available_width() - 150.0).max(80.0)));
                if r.lost_focus() && self.lib_query.is_empty() {
                    self.lib_search_open = false;
                }
            } else if icon_button(ui, Icon::Search, 32.0, 0.5, sub, text, true).on_hover_text("Search in Your Library").clicked() {
                self.lib_search_open = true;
            }
            let current_key = library_sort_key(&self.settings.lib_sort);
            let current_label = library_sort_label(&self.settings.lib_sort);
            let mut sort_pick: Option<&'static str> = None;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(12.0);
                ui.menu_button(egui::RichText::new(format!("{current_label} ▾")).color(sub).font(regular(14.0)), |ui| {
                    ui.set_min_width(170.0);
                    for (key, label) in LIB_SORTS {
                        if ui.selectable_label(current_key == key, label).clicked() {
                            sort_pick = Some(key);
                            ui.close();
                        }
                    }
                })
                .response
                .on_hover_text("Sort Your Library");
            });
            if let Some(key) = sort_pick {
                self.settings.lib_sort = key.to_string();
                self.save_settings();
            }
        });
        ui.add_space(4.0);

        if self.lib_filter.is_none()||self.lib_filter==Some("playlist"){
            ui.horizontal(|ui|{ui.add_space(12.);ui.vertical(|ui|self.sidebar_link_controls(ui));});
            ui.add_space(4.);
        }
        let rows = self.sidebar_rows();

        egui::ScrollArea::vertical().id_salt("library").auto_shrink([false, false]).show(ui, |ui| {
            if !self.library_loaded && self.conn == Conn::Connected && self.mixes.reading() {
                ui.add_space(20.0);
                ui.horizontal(|ui| {
                    ui.add_space(16.0);
                    ui.spinner();
                });
            }
            // Only covers near the viewport are loaded: the sidebar used to request every library
            // cover at once, including rows far below the fold.
            let near = ui.clip_rect().expand2(vec2(0.0, 64.0 * 2.0));
            for c in rows {
                let w = ui.available_width();
                let (rect, resp) = ui.allocate_exact_size(vec2(w, 64.0), Sense::click());
                let row = rect.shrink2(vec2(8.0, 0.0));
                let p = ui.painter().clone();
                let open = self.route == Route::Open(c.uri.clone()) || (self.is_weekly_sidebar_uri(&c.uri) && self.route == Route::Weekly);
                // A song dragged over a playlist you can add to lights it up; letting go adds it.
                let drop_target = c.edit && egui::DragAndDrop::has_payload_of_type::<DragSongs>(ui.ctx());
                let drop_hover = drop_target && resp.dnd_hover_payload::<DragSongs>().is_some();
                if drop_hover {
                    p.rect_filled(row, 6.0, self.c("highlight-elevated"));
                    p.rect_stroke(row, 6.0, Stroke::new(2.0, self.c("accent")), egui::StrokeKind::Inside);
                } else if open {
                    p.rect_filled(row, 6.0, self.c("highlight-elevated"));
                } else if resp.hovered() && !drop_target {
                    p.rect_filled(row, 6.0, self.c("highlight"));
                }
                if c.edit {
                    if let Some(d) = resp.dnd_release_payload::<DragSongs>() {
                        if c.uri == LIKED {
                            for u in &d.uris {
                                self.edit("libAdd", json!(u), "Added to Liked Songs", &[LIKED]);
                            }
                        } else {
                            self.add_to_playlist(&c, d.uris.clone());
                        }
                    }
                }
                let img = Rect::from_min_size(row.min + vec2(8.0, 8.0), Vec2::splat(48.0));
                if c.kind == "collection" {
                    liked_cover(&p, img, self.c("accent"), self.c("button-active"));
                } else if made_for_you::official_shortcut(&c.uri).is_some(){
                    self.shortcut_cover(&p,img,&c.uri);
                } else if near.intersects(rect) {
                    self.cov(&p, img, &c.img, 4.0, c.kind == "artist");
                }
                let playing_here = !self.state.ctx.is_empty() && self.state.ctx == c.uri;
                let tx = img.right() + 12.0;
                let maxw = row.right() - tx - 30.0;
                text_clip(&p, pos2(tx, img.top() + 3.0), Align2::LEFT_TOP, &c.name, regular(16.0), if playing_here { self.c("accent") } else { text }, maxw);
                let mut sx = tx;
                if c.pinned {
                    icons::paint(&p, Rect::from_min_size(pos2(sx, img.top() + 29.0), Vec2::splat(13.0)), Icon::Pin, self.c("accent"));
                    sx += 17.0;
                }
                text_clip(&p, pos2(sx, img.top() + 27.0), Align2::LEFT_TOP, &c.sub, regular(14.0), sub, maxw - (sx - tx));
                if playing_here && self.state.playing {
                    icons::paint(&p, Rect::from_center_size(pos2(row.right() - 18.0, row.center().y), Vec2::splat(14.0)), Icon::Bars, self.c("accent"));
                }
                let guarded=self.can_open_without_playlist_action(&c.uri);
                if resp.double_clicked() && !guarded {
                    self.play(&c.uri,None);
                } else if resp.clicked() {
                    self.open_sidebar_card(ui.ctx(),&c.uri);
                }
                resp.widget_info(||egui::WidgetInfo::labeled(egui::Role::Button,true,&c.name));
                let resp=resp.on_hover_text(format!("{} — {}",c.name,c.sub));
                resp.context_menu(|ui|self.sidebar_context_menu(ui,&c));

            }
            ui.add_space(12.0);
        });
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(uri: &str, name: &str, sub: &str, kind: &str) -> Card {
        Card { kind: kind.into(), uri: uri.into(), name: name.into(), sub: sub.into(), ..Default::default() }
    }

    fn names(rows: &[Card]) -> Vec<&str> {
        rows.iter().map(|c| c.name.as_str()).collect()
    }

    #[test]
    fn every_sort_key_has_a_label_and_falls_back_to_recents() {
        assert_eq!(library_sort_label(""), "Recents");
        assert_eq!(library_sort_label("added"), "Recently added");
        assert_eq!(library_sort_label("name"), "A–Z");
        assert_eq!(library_sort_label("creator"), "Creator");
        assert_eq!(library_sort_label("unknown"), "Recents");
    }

    #[test]
    fn recents_keeps_spotify_order_with_pins_first_and_liked_songs_always_first() {
        let mut a = card("spotify:playlist:a", "Bravo", "Playlist • Zoe", "playlist");
        let b = card("spotify:playlist:b", "Alpha", "Playlist • Amy", "playlist");
        let c = card("spotify:album:c", "Charlie", "Album • Bob", "album");
        a.pinned = true;
        let rows = library_rows(&[a, b, c], None, "", "", &[]);
        assert_eq!(names(&rows), ["Liked Songs", "Bravo", "Alpha", "Charlie"]);
        let rows = library_rows(&rows[1..], None, "", "", &["spotify:album:c".to_string()]);
        assert_eq!(names(&rows), ["Liked Songs", "Bravo", "Charlie", "Alpha"]);
    }

    #[test]
    fn added_reverses_library_order_while_pins_stay_on_top() {
        let mut a = card("spotify:playlist:a", "Bravo", "Playlist • Zoe", "playlist");
        let b = card("spotify:playlist:b", "Alpha", "Playlist • Amy", "playlist");
        let c = card("spotify:playlist:c", "Charlie", "Playlist • Bob", "playlist");
        a.pinned = true;
        let rows = library_rows(&[a, b, c], None, "", "added", &[]);
        assert_eq!(names(&rows), ["Liked Songs", "Bravo", "Charlie", "Alpha"]);
    }

    #[test]
    fn name_and_creator_sorts_order_the_unpinned_items() {
        let cards = vec![
            card("spotify:playlist:a", "Bravo", "Playlist • Zoe", "playlist"),
            card("spotify:playlist:b", "Charlie", "Playlist • Amy", "playlist"),
            card("spotify:playlist:c", "Alpha", "Playlist • Bob", "playlist"),
        ];
        let by_name = library_rows(&cards, None, "", "name", &[]);
        assert_eq!(names(&by_name), ["Liked Songs", "Alpha", "Bravo", "Charlie"]);
        let by_creator = library_rows(&cards, None, "", "creator", &[]);
        assert_eq!(names(&by_creator), ["Liked Songs", "Charlie", "Alpha", "Bravo"]);
    }

    #[test]
    fn type_filter_and_search_apply_before_sort_and_keep_liked_songs_first() {
        let cards = vec![
            card("spotify:playlist:a", "Road trip", "Playlist • Gekke Tovie", "playlist"),
            card("spotify:album:b", "Road album", "Album • Someone", "album"),
            card("spotify:playlist:c", "Quiet", "Playlist • Gekke Tovie", "playlist"),
        ];
        let albums = library_rows(&cards, Some("album"), "", "", &[]);
        assert_eq!(names(&albums), ["Road album"]);
        let found = library_rows(&cards, Some("playlist"), "ROAD", "", &[]);
        assert_eq!(names(&found), ["Road trip"]);
        let all = library_rows(&cards, None, "", "name", &[]);
        assert_eq!(all[0].name, "Liked Songs");
    }

    #[test]
    fn local_pins_toggle_and_count_as_pinned() {
        let c = card("spotify:playlist:a", "Mine", "Playlist • Gekke Tovie", "playlist");
        let mut pins = Vec::new();
        assert!(!is_pinned(&c, &pins));
        assert!(toggle_pin(&mut pins, &c.uri));
        assert!(is_pinned(&c, &pins));
        assert!(toggle_pin(&mut pins, &c.uri) == false);
        assert!(!is_pinned(&c, &pins));
        assert!(pins.is_empty());
    }
}

