use super::*;

impl TonApp {
    // The title/cover's secondary click and the keyboard/touch-friendly ellipsis are two
    // entrances to precisely the same menu. A restricted / weekly page gets link and local
    // pin actions only; never offer an edit that assumes writable or even readable tracks.
    pub(super) fn playlist_header_menu(&mut self, ui: &mut Ui, uri: &str, name: &str, owner: Option<bool>, editable: bool) {
        ui.set_min_width(202.);
        let Some(canonical) = made_for_you::playlist_uri(uri) else { return };
        let url = format!("https://open.spotify.com/playlist/{}", &canonical["spotify:playlist:".len()..]);
        let card = Card { uri: canonical, kind: "playlist".into(), name: name.into(), ..Default::default() };
        let pinned = self.sidebar_pinned(&card);
        let pin_label = if pinned { "Unpin from Your Library" } else { "Pin in Your Library" };
        if menu_action(ui, if pinned { Icon::Unpin } else { Icon::Pin }, pin_label, menu_key(egui::Key::P),
            self.conn == Conn::Connected && !self.mixes.account.is_empty())
            .clicked()
        {
            if self.toggle_sidebar_pin(&card) {
                #[cfg(not(test))]
                self.save_settings();
                #[cfg(test)]
                if !self.offline_fixture { self.save_settings(); }
            }
            ui.close();
        }
        if menu_action(ui, Icon::ExternalLink, "Open playlist on Spotify", menu_key(egui::Key::O), true).clicked() {
            ui.ctx().open_url(egui::OpenUrl::new_tab(url.clone()));
            ui.close();
        }
        if menu_action(ui, Icon::Link, "Copy link", menu_key(egui::Key::C), true).clicked() {
            ui.ctx().copy_text(url);
            self.notify("Link copied to clipboard");
            ui.close();
        }
        if let Some(own) = owner {
            ui.separator();
            if menu_action(ui, Icon::Duplicate, "Make a duplicate", None, true).clicked() {
                let (op, arg, done) = duplicate_playlist_edit(uri, name);
                self.edit(op, arg, done, &[]);
                ui.close();
            }
            if own {
                if editable && menu_action(ui, Icon::Edit, "Edit details", None, true).clicked() {
                    self.open_edit_details_from_page(uri);
                    ui.close();
                }
                if menu_action(ui, Icon::Trash, "Delete", None, true).clicked() {
                    self.delete_playlist = Some((uri.into(), name.into()));
                    ui.close();
                }
            }
        }
    }

    pub(super) fn playlist_more(&mut self, ui: &mut Ui, uri: &str, name: &str, owner: Option<bool>, editable: bool) {
        ui.menu_button(egui::RichText::new("•••").font(bold(15.)).color(self.c("subtext")), |ui| {
            self.playlist_header_menu(ui, uri, name, owner, editable);
        }).response.on_hover_text("More playlist options");
    }

    pub(super) fn collection_page(&mut self, ui: &mut Ui, uri: &str) {
        let text = self.c("text");
        let sub = self.c("subtext");
        let data = match self.pages.get(uri) {
            Some(PageData::Ready(c)) => c.clone(),
            Some(PageData::Failed(e)) => {
                let e = e.clone();
                ui.add_space(40.0);
                ui.vertical_centered(|ui| {
                    ui.label(egui::RichText::new("Couldn't open this page").font(bold(20.0)));
                    ui.label(egui::RichText::new(e).color(sub));
                    made_for_you::spotify_link(ui, uri);
                    if pill(ui, "Try again", self.c("button"), on(self.c("button")), None).clicked() {
                        self.pages.insert(uri.to_string(), PageData::Loading);
                        self.bridge.send(Cmd::Open(uri.to_string()));
                    }
                });
                return;
            }
            _ => {
                ui.add_space(60.0);
                ui.vertical_centered(|ui| {
                    ui.spinner();
                    if self.conn != Conn::Connected {
                        ui.label("Waiting for your Spotify app.");
                        made_for_you::spotify_link(ui, uri);
                    }
                });
                return;
            }
        };
        if !data.items_status.is_empty() {
            // Metadata and track access are different. Do not render a fake empty table,
            // actions that require its contents, or trigger recommendation lookups.
            ui.add_space(24.0);
            let pad = content_pad(ui.available_width());
            ui.horizontal(|ui| {
                ui.add_space(pad);
                ui.vertical(|ui| {
                    if !data.img.is_empty() {
                        let (r,_) = ui.allocate_exact_size(Vec2::splat(112.), Sense::hover());
                        self.cov(ui.painter(),r,&data.img,5.,false);
                    }
                    let name = if data.name.is_empty() {
                        self.library.iter().find(|c| c.uri == uri).map(|c| c.name.as_str()).filter(|n|!n.is_empty()).unwrap_or("Spotify playlist")
                    } else { &data.name };
                    let name = name.to_string();
                    ui.add(egui::Label::new(egui::RichText::new(&name).heading()).sense(Sense::click()))
                        .context_menu(|ui| self.playlist_header_menu(ui, uri, &name, None, false));
                    if !data.owner.is_empty() { ui.label(&data.owner); }
                    ui.label(match data.items_status.as_str() {
                        "limited" => "Spotify is rate-limiting requests. Try again later.",
                        "unavailable" => "Spotify hasn't shared the track list with ToneBox for this account.",
                        _ => "The track list couldn't be loaded from Spotify.",
                    });
                    made_for_you::spotify_link(ui, uri);
                    self.playlist_more(ui, uri, &name, None, false);
                    if data.items_status != "unavailable" && self.conn == Conn::Connected
                        && self.mixes.can_retry_page(uri)
                        && ui.button("Retry track list").clicked() {
                        self.pages.insert(uri.into(), PageData::Loading);
                        self.bridge.send(Cmd::Open(uri.into()));
                    }
                });
            });
            return;
        }
        let liked = uri == "spotify:collection:tracks";
        // Ownership must survive the playlist leaving Your Library: the page menu still needs
        // Edit details and Delete, and saving it again must add an own playlist back as one.
        let own_playlist = uri.starts_with("spotify:playlist:")
            && (data.own || self.library.iter().any(|c| c.uri == data.ctx && c.own));
        let avg = data.img.split('|').next().and_then(|u| self.images.get(u)).map(|(_, c)| c);
        let base = if liked { mix(self.c("accent"), Color32::from_rgb(80, 56, 160), 0.5) } else { avg.unwrap_or(self.c("card")) };
        self.header_gradient(ui, base, 420.0);
        egui::ScrollArea::vertical().id_salt(("page", uri)).auto_shrink([false, false]).show(ui, |ui| {
            let pad = content_pad(ui.available_width());
            let width = ui.available_width();
            let mut cover_rect = None;
            let header = ui.scope_builder(egui::UiBuilder::new().sense(
                if uri.starts_with("spotify:playlist:") { Sense::click() } else { Sense::hover() }
            ), |ui| {
            if self.mcloud_on() && uri.starts_with("spotify:artist:") {
                self.mcloud_artist_header(ui, &data, base);
            } else if !self.extra_collection_header(ui,&data,liked) {
            // Header: cover, type, big title, meta line.
            let textmode=self.expressive_kind()==Some(crate::themes::expressive::Kind::Text);
            let compact=textmode.then(|| expressive::text_header(ui.painter(), &data.name, width-pad*2., text));
            let (hrect, _) = ui.allocate_exact_size(vec2(width, compact.as_ref().map_or(280., |h| h.height)), Sense::hover());
            let p = ui.painter().clone();
            let cs = (hrect.height() - 48.0).min(232.0);
            let img = Rect::from_min_size(pos2(hrect.left() + pad, hrect.bottom() - cs - 24.0), Vec2::splat(cs));
            if !textmode {
            if self.expressive_kind()!=Some(crate::themes::expressive::Kind::Ziro) {p.rect_filled(img.translate(vec2(0.0, 4.0)).expand(2.0), 6.0, with_alpha(Color32::BLACK, 0.35));}
            if liked {
                liked_cover(&p, img, self.c("accent"), self.c("button-active"));
            } else {
                self.cov(&p, img, &data.img, 6.0, uri.starts_with("spotify:artist:"));
            }
            if uri.starts_with("spotify:playlist:") { cover_rect = Some(img); }
            }
            let tx = if textmode {hrect.left()+pad}else{img.right()+24.0};
            let tw = hrect.right() - tx - pad;
            let type_y=compact.as_ref().map_or(img.top()+40.,|h| hrect.top()+h.type_y);
            text_clip(&p, pos2(tx,type_y), Align2::LEFT_TOP, &data.sub, regular(14.0), text, tw);
            if let Some(h)=&compact {
                p.galley(pos2(tx,hrect.top()+h.title_y),h.title.clone(),text);
            }else{
            let title_size = Self::header_title_size(|size| p.layout_no_wrap(data.name.clone(), bold(size), text).size().x <= tw);
            text_wrap(&p, pos2(tx, img.top() + 62.0), &data.name, bold(title_size), text, tw, 2);
            }
            let total: f64 = data.tracks.iter().map(|t| t.ms).sum();
            let mut meta = vec![];
            if !data.owner.is_empty() {
                meta.push(data.owner.clone());
            }
            if !data.year.is_empty() {
                meta.push(data.year.clone());
            }
            if !uri.starts_with("spotify:artist:") {
                meta.push(format!("{} songs, {}", data.tracks.len(), fmt_total(total)));
            }
            let (meta_y,anchor)=compact.as_ref().map_or((img.bottom()-4.,Align2::LEFT_BOTTOM),|h|(hrect.top()+h.meta_y,Align2::LEFT_TOP));
            text_clip(&p, pos2(tx,meta_y), anchor, &meta.join(" • "), regular(14.0), text, tw);

            }
            }).response;
            if own_playlist && data.editable && let Some(img) = cover_rect {
                let cover_open = ui.interact(img, ui.scope_id().with(("playlist-cover-edit", uri)), Sense::click());
                if cover_choose_button(ui, uri, img) {
                    self.change_playlist_image(uri);
                } else if cover_open.clicked() {
                    self.open_edit_details(uri, &data);
                }
            }
            if uri.starts_with("spotify:playlist:") {
                header.context_menu(|ui| self.playlist_header_menu(ui, uri, &data.name, Some(own_playlist), own_playlist && data.editable));
            }
            // Action bar.
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.add_space(pad);
                let here = self.state.ctx == data.ctx;
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(56.0), Sense::click());
                play_circle(ui.painter(), r.center(), 56.0, self.c("button"), here && self.state.playing, resp.hovered());
                if resp.clicked() {
                    if here { self.control("toggle", json!(null)) } else { self.play(&data.ctx, None) }
                }
                ui.add_space(16.0);
                let sh = self.state.shuffle;
                if icon_button(ui, Icon::Shuffle, 40.0, 0.7, if sh { self.c("accent") } else { sub }, text, true).on_hover_text("Shuffle").clicked() {
                    self.control("shuffle", json!(null));
                }
                // Save or follow this page, as Spotify's own page has it. An own playlist is
                // never removed from Your Library from here; when saved it only shows a status.
                if !liked {
                    ui.add_space(12.0);
                    let saved = self.library.iter().any(|c| c.uri == data.ctx);
                    let artist = uri.starts_with("spotify:artist:");
                    let label = if artist {
                        if saved { "Following" } else { "Follow" }
                    } else if saved {
                        "Saved"
                    } else {
                        "Save"
                    };
                    let fill = self.c("main-elevated");
                    let outline = Some(with_alpha(sub, 0.5));
                    match collection_save_action(own_playlist, saved) {
                        Some(save) => {
                            let hint = if artist {
                                if save { "Follow this artist" } else { "Unfollow this artist" }
                            } else if save {
                                "Save to Your Library"
                            } else {
                                "Remove from Your Library. It stays in Spotify."
                            };
                            if pill(ui, label, fill, text, outline).on_hover_text(hint).clicked() {
                                let kind = if uri.starts_with("spotify:playlist:") {
                                    "playlist"
                                } else if uri.starts_with("spotify:album:") {
                                    "album"
                                } else if uri.starts_with("spotify:artist:") {
                                    "artist"
                                } else {
                                    ""
                                };
                                let card_sub = if data.owner.is_empty() { data.sub.clone() } else { format!("{} • {}", data.sub, data.owner) };
                                let card = Card {
                                    kind: kind.into(),
                                    uri: data.ctx.clone(),
                                    name: data.name.clone(),
                                    sub: card_sub,
                                    img: data.img.clone(),
                                    pinned: false,
                                    edit: own_playlist,
                                    own: own_playlist,
                                    editable: data.editable,
                                    custom_img: data.custom_img,
                                };
                                self.toggle_library_saved(&data.ctx, save, Some(card));
                            }
                        }
                        None => {
                            status_pill(ui, label, fill, text, outline).on_hover_text("Your own playlist stays in Your Library");
                        }
                    }
                }
                // A playlist's own menu: copy it, duplicate it, or rename or delete it when it is yours.
                if uri.starts_with("spotify:playlist:") {
                    self.playlist_more(ui, uri, &data.name, Some(own_playlist), own_playlist && data.editable);
                }
                // Album and artist pages get their own menu: share the page, or jump from an
                // album to the artist of its first track.
                if uri.starts_with("spotify:album:") || uri.starts_with("spotify:artist:") {
                    let kind = if uri.starts_with("spotify:album:") { "album" } else { "artist" };
                    let artist_to_open = if kind == "album" {
                        data.tracks
                            .iter()
                            .find_map(|t| t.artists.first())
                            .filter(|a| a.uri.starts_with("spotify:artist:"))
                            .map(|a| a.uri.clone())
                    } else {
                        None
                    };
                    let mut go_artist = false;
                    ui.menu_button(egui::RichText::new("•••").font(bold(15.0)).color(sub), |ui| {
                        ui.set_min_width(180.0);
                        if ui.button("Copy link").clicked() {
                            if let Some(link) = page_link(&data.ctx, kind) {
                                ui.ctx().copy_text(link);
                                self.notify("Link copied to clipboard");
                            }
                            ui.close();
                        }
                        ui.menu_button("Share", |ui| {
                            if let Some(embed) = page_embed(&data.ctx, kind) {
                                if ui.button("Copy embed code").clicked() {
                                    ui.ctx().copy_text(embed);
                                    self.notify("Embed code copied");
                                    ui.close();
                                }
                            }
                        });
                        if artist_to_open.is_some() {
                            ui.separator();
                            if ui.button("Go to artist").clicked() {
                                go_artist = true;
                                ui.close();
                            }
                        }
                    });
                    if go_artist {
                        if let Some(artist_uri) = artist_to_open {
                            self.go(Route::Open(artist_uri));
                        }
                    }
                }
                if let Some(d) = (!data.desc.is_empty()).then(|| data.desc.clone()) {
                    ui.add_space(12.0);
                    ui.label(egui::RichText::new(strip_html(&d)).color(sub).font(regular(13.0)));
                }
            });
            if uri.starts_with("spotify:playlist:") {
                if data.tracks.is_empty() { ui.horizontal(|ui| { ui.add_space(pad); ui.label("No tracks in this playlist."); }); }
            }
            ui.add_space(16.0);
            let is_artist = uri.starts_with("spotify:artist:");
            if is_artist {
                ui.horizontal(|ui| {
                    ui.add_space(pad);
                    ui.label(egui::RichText::new("Popular").font(bold(24.0)));
                });
                ui.add_space(8.0);
            }
            let show_album = !uri.starts_with("spotify:album:");
            let show_added = !is_artist && !uri.starts_with("spotify:album:");
            // Filter the list locally. The rows stay the real tracks, so play, selection and the
            // context menu work on the filtered rows exactly as on the full list.
            if !is_artist {
                ui.horizontal(|ui| {
                    ui.add_space(pad);
                    let current = collection_sort_key(&self.collection_sort);
                    let mut pick: Option<&'static str> = None;
                    ui.menu_button(
                        egui::RichText::new(format!("Sort: {} ▾", collection_sort_label(current))).color(sub).font(regular(14.0)),
                        |ui| {
                            ui.set_min_width(170.0);
                            for (key, label) in COLLECTION_SORTS {
                                if ui.selectable_label(current == key, label).clicked() {
                                    pick = Some(key);
                                    ui.close();
                                }
                            }
                        },
                    )
                    .response
                    .on_hover_text("Sort songs");
                    if let Some(key) = pick {
                        if key != current {
                            self.selected = None;
                        }
                        self.collection_sort = key.to_string();
                        if key.is_empty() {
                            self.collection_desc = false;
                        }
                    }
                    if !current.is_empty() {
                        let dir = if self.collection_desc { "Descending" } else { "Ascending" };
                        if pill(ui, dir, self.c("main-elevated"), text, Some(with_alpha(sub, 0.5))).on_hover_text("Reverse sort order").clicked() {
                            self.collection_desc = !self.collection_desc;
                            self.selected = None;
                        }
                    }
                    ui.add_space(8.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.collection_filter)
                            .hint_text("Filter songs")
                            .font(regular(14.0))
                            .desired_width(180.0),
                    );
                    let active = !self.collection_filter.trim().is_empty();
                    if active && pill(ui, "Clear", Color32::TRANSPARENT, text, Some(sub)).clicked() {
                        self.collection_filter.clear();
                    }
                    if active {
                        let q = self.collection_filter.trim().to_lowercase();
                        let n = data.tracks.iter().filter(|t| track_matches_filter(t, &q)).count();
                        ui.label(egui::RichText::new(format!("{} of {} songs", n, data.tracks.len())).font(regular(13.0)).color(sub));
                    }
                });
                ui.add_space(8.0);
            }
            let query = self.collection_filter.trim().to_lowercase();
            let filtered: Vec<Track> = if query.is_empty() {
                data.tracks.clone()
            } else {
                data.tracks.iter().filter(|t| track_matches_filter(t, &query)).cloned().collect()
            };
            let shown: Vec<Track> = if is_artist {
                filtered
            } else {
                sort_collection_tracks(&filtered, &self.collection_sort, self.collection_desc)
            };
            if !query.is_empty() && shown.is_empty() {
                ui.horizontal(|ui| {
                    ui.add_space(pad);
                    ui.label(egui::RichText::new(format!("No songs match \"{}\"", self.collection_filter.trim())).font(regular(14.0)).color(sub));
                });
            } else {
                self.track_table(ui, pad, &shown, &data.ctx, show_album, show_added, !is_artist);
            }
            if uri.starts_with("spotify:playlist:") {
                let rec_state = self.recs.get(uri).map(|e| e.state.clone());
                self.recommendation_section(ui, pad, &data, own_playlist, rec_state);
            }
            if !data.related.is_empty() {
                ui.add_space(24.0);
                self.shelf(ui, pad, "", "Discography", &data.related.clone());
            }
            ui.add_space(32.0);
        });
    }

    /// Suggested songs under a playlist. The reasons come from Spotify's playlist candidates,
    /// artist overlap, song length and optional audio analysis; the basis line says honestly
    /// when audio data was missing and tempo/mood were estimated.
    fn recommendation_section(&mut self, ui: &mut Ui, pad: f32, data: &Collection, own_playlist: bool, rec_state: Option<RecState>) {
        let text = self.c("text");
        let sub = self.c("subtext");
        ui.add_space(28.0);
        ui.horizontal(|ui| {
            ui.add_space(pad);
            ui.label(egui::RichText::new("Recommended for this playlist").font(bold(24.0)).color(text));
        });
        ui.add_space(6.0);
        match rec_state {
            Some(RecState::Loading) | None => {
                ui.horizontal(|ui| {
                    ui.add_space(pad);
                    ui.spinner();
                    ui.label(egui::RichText::new("Finding songs that fit this playlist…").font(regular(14.0)).color(sub));
                });
            }
            Some(RecState::Failed(e)) => {
                ui.horizontal(|ui| {
                    ui.add_space(pad);
                    ui.label(egui::RichText::new(format!("Could not load suggestions: {e}")).font(regular(14.0)).color(sub));
                });
            }
            Some(RecState::Ready(set)) => {
                if set.items.is_empty() {
                    ui.horizontal(|ui| {
                        ui.add_space(pad);
                        ui.label(egui::RichText::new("No suggestions for this playlist right now.").font(regular(14.0)).color(sub));
                    });
                } else {
                    ui.horizontal_wrapped(|ui| {
                        ui.add_space(pad);
                        let basis = if set.using_audio {
                            format!("{} Measured audio for {} playlist song{}.", set.basis, set.feature_tracks, if set.feature_tracks == 1 { "" } else { "s" })
                        } else {
                            set.basis.clone()
                        };
                        ui.label(egui::RichText::new(basis).font(regular(13.0)).color(sub));
                    });
                    ui.add_space(8.0);
                    let editable = own_playlist || self.library.iter().any(|c| c.uri == data.ctx && c.edit);
                    let fill = self.c("main-elevated");
                    let outline = Some(with_alpha(sub, 0.5));
                    for s in &set.items {
                        ui.horizontal(|ui| {
                            ui.add_space(pad);
                            let (img_rect, _) = ui.allocate_exact_size(Vec2::splat(48.0), Sense::hover());
                            self.cov(ui.painter(), img_rect, &s.track.img, 4.0, false);
                            ui.add_space(8.0);
                            let buttons_w = if editable { 300.0 } else { 150.0 };
                            let text_w = (ui.available_width() - buttons_w).max(110.0);
                            ui.allocate_ui_with_layout(vec2(text_w, 52.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                ui.add(egui::Label::new(egui::RichText::new(&s.track.name).font(regular(15.0)).color(text)).truncate());
                                let ar = s.track.artists.iter().map(|a| a.name.as_str()).filter(|n| !n.is_empty()).collect::<Vec<_>>().join(", ");
                                ui.add(egui::Label::new(egui::RichText::new(ar).font(regular(13.0)).color(sub)).truncate());
                                ui.add(egui::Label::new(egui::RichText::new(s.reasons.join(" · ")).font(regular(12.0)).color(mix(self.c("accent"), sub, 0.45))).truncate())
                                    .on_hover_text(format!("{} confidence · match source: {}", s.confidence, s.source));
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if pill(ui, "Add to queue", fill, text, outline).on_hover_text("Add to queue").clicked() {
                                    self.control("queue", json!(s.track.uri));
                                    self.notify(format!("Added {} to the queue", s.track.name));
                                }
                                if editable {
                                    if pill(ui, "Add to playlist", fill, text, outline).on_hover_text(format!("Add to {}", data.name)).clicked() {
                                        self.add_songs(&data.ctx, &data.name, vec![s.track.uri.clone()], true);
                                    }
                                } else {
                                    self.add_to_playlist_menu(ui, &s.track.uri, &s.track.name);
                                }
                            });
                        });
                        ui.add_space(6.0);
                    }
                }
            }
        }
    }

    /// Title size for a collection header: 72, 48 or 32 px, whichever keeps the name on one line
    /// in the available width. 32 px may wrap to two lines, which still ends above the meta
    /// line; a 72 px title at a narrow width used to wrap into the meta line below it.
    fn header_title_size(fits: impl Fn(f32) -> bool) -> f32 {
        for size in [72.0, 48.0, 32.0] {
            if fits(size) {
                return size;
            }
        }
        32.0
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn track_table(&mut self, ui: &mut Ui, pad: f32, tracks: &[Track], ctx: &str, show_album: bool, show_added: bool, header: bool) {
        let ix = if self.broad_transport_type() {48.} else {INDEX_COL};
        let text = self.c("text");
        let sub = self.c("subtext");
        let width = ui.available_width() - pad * 2.0;
        let album_col = show_album && width > 640.0;
        let added_col = show_added && width > 900.0;
        let dur_w = 72.0;
        let title_w = if album_col { (width - ix - dur_w - if added_col { 160.0 } else { 0.0 }) * 0.55 } else { width - ix - dur_w - 16.0 };
        let album_x = ix + 16.0 + title_w + 16.0;
        let added_x = width - dur_w - 160.0;
        if header {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
            let row = Rect::from_min_size(pos2(r.left() + pad, r.top()), vec2(width, 36.0));
            let p = ui.painter();
            let sub=self.extra_table_header(p,row,&[ix+5., if album_col {album_x-5.}else{0.}, if added_col {added_x-5.}else{0.},width-dur_w]).unwrap_or(sub);
            p.text(pos2(row.left() + ix / 2.0, row.center().y), Align2::CENTER_CENTER, "#", regular(14.0), sub);
            p.text(pos2(row.left() + ix + 16.0, row.center().y), Align2::LEFT_CENTER, "Title", regular(14.0), sub);
            if album_col {
                p.text(pos2(row.left() + album_x, row.center().y), Align2::LEFT_CENTER, "Album", regular(14.0), sub);
            }
            if added_col {
                p.text(pos2(row.left() + added_x, row.center().y), Align2::LEFT_CENTER, "Date added", regular(14.0), sub);
            }
            icons::paint(p, Rect::from_center_size(pos2(row.right() - 36.0, row.center().y), Vec2::splat(16.0)), Icon::Clock, sub);
            p.line_segment([pos2(row.left(), row.bottom()), pos2(row.right(), row.bottom())], Stroke::new(1.0, with_alpha(self.c("border-inactive"), 0.6)));
            ui.add_space(8.0);
        }
        let row_h = self.shape().row;
        // Only covers near the viewport are loaded: a long list used to request and upload every
        // album cover at once, which cost hundreds of MB of driver memory for rows nobody saw.
        let near = ui.clip_rect().expand2(vec2(0.0, row_h * 2.0));
        for (i, t) in tracks.iter().enumerate() {
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click_and_drag());
            let row = Rect::from_min_size(pos2(r.left() + pad, r.top()), vec2(width, row_h));
            if !t.uri.is_empty() && t.uri.starts_with("spotify:") {
                let artist = t.artists.first().map(|a| a.name.as_str()).unwrap_or("");
                resp.dnd_set_drag_payload(DragSongs {
                    uris: vec![t.uri.clone()],
                    label: if artist.is_empty() { t.name.clone() } else { format!("{} • {artist}", t.name) },
                });
            }
            let p = ui.painter().clone();
            let current = !t.uri.is_empty() && t.uri == self.state.uri;
            let selected = self.selected.as_deref() == Some(&*format!("{}#{}", t.uri, i));
            if selected {
                p.rect_filled(row, 4.0, self.c("highlight-elevated"));
            } else if resp.hovered() {
                p.rect_filled(row, 4.0, self.c("highlight"));
            }
            let ic = pos2(row.left() + ix / 2.0, row.center().y);
            let hover_play = ui.interact(Rect::from_center_size(ic, Vec2::splat(28.0)), ui.scope_id().with(("rp", i, &t.uri)), Sense::click());
            if resp.hovered() || hover_play.hovered() {
                icons::paint(&p, Rect::from_center_size(ic, Vec2::splat(14.0)), if current && self.state.playing { Icon::Pause } else { Icon::Play }, text);
            } else if current && self.state.playing {
                icons::paint(&p, Rect::from_center_size(ic, Vec2::splat(14.0)), Icon::Bars, self.c("accent"));
            } else {
                p.text(ic, Align2::CENTER_CENTER, format!("{}", i + 1), regular(15.0), if current { self.c("accent") } else { sub });
            }
            let mut tx = row.left() + ix + 16.0;
            if show_album && !t.img.is_empty() && self.expressive_kind()!=Some(crate::themes::expressive::Kind::Text) {
                let img = Rect::from_min_size(pos2(tx, row.center().y - 20.0), Vec2::splat(40.0));
                if near.intersects(row) {
                    self.cov(&p, img, &t.img, 4.0, false);
                }
                tx = img.right() + 12.0;
            }
            let tw = row.left() + ix + 16.0 + title_w - tx;
            let fade = if t.playable { 1.0 } else { 0.45 };
            text_clip(&p, pos2(tx, row.center().y - 2.0), Align2::LEFT_BOTTOM, &t.name, regular(if self.broad_transport_type() {18.} else {16.}), with_alpha(if current { self.c("accent") } else { text }, fade), tw);
            let artists = t.artists.iter().map(|a| a.name.as_str()).filter(|n| !n.is_empty()).collect::<Vec<_>>().join(", ");
            let mut ax = tx;
            if t.explicit {
                let e = Rect::from_min_size(pos2(ax, row.center().y + 4.0), vec2(16.0, 16.0));
                p.rect_filled(e, 2.0, with_alpha(sub, 0.7));
                p.text(e.center(), Align2::CENTER_CENTER, "E", bold(10.0), self.c("main"));
                ax += 22.0;
            }
            text_clip(&p, pos2(ax, row.center().y + 4.0), Align2::LEFT_TOP, &artists, regular(if self.broad_transport_type() {16.} else {14.}), with_alpha(sub, fade), tw - (ax - tx));
            if album_col {
                text_clip(&p, pos2(row.left() + album_x, row.center().y), Align2::LEFT_CENTER, &t.album.name, regular(14.0), sub, (if added_col { added_x } else { width - dur_w }) - album_x - 16.0);
            }
            if added_col {
                p.text(pos2(row.left() + added_x, row.center().y), Align2::LEFT_CENTER, &t.added, regular(14.0), sub);
            }
            // Search results do not carry a length; leave the column empty instead of 0:00.
            let dur = if t.ms > 0.0 { fmt_ms(t.ms) } else { String::new() };
            p.text(pos2(row.right() - 24.0, row.center().y), Align2::RIGHT_CENTER, dur, regular(14.0), sub);
            if hover_play.clicked() {
                if current { self.control("toggle", json!(null)) } else { self.play(ctx, Some(t)) }
            } else if resp.double_clicked() {
                self.play(ctx, Some(t));
            } else if resp.clicked() {
                self.selected = Some(format!("{}#{}", t.uri, i));
            }
            let t2 = t.clone();
            resp.context_menu(|ui| self.song_menu(ui, &t2, ctx));
        }
    }

    pub(super) fn search_page(&mut self, ui: &mut Ui) {
        let sub = self.c("subtext");
        egui::ScrollArea::vertical().id_salt("search").auto_shrink([false, false]).show(ui, |ui| {
            let pad = content_pad(ui.available_width());
            ui.add_space(20.0);
            let res = match &self.search_res {
                None => {
                    ui.horizontal(|ui| {
                        ui.add_space(pad);
                        ui.label(egui::RichText::new("Start typing to search Spotify").font(bold(24.0)));
                    });
                    ui.add_space(16.0);
                    let lib: Vec<Card> = self.library.iter().take(12).cloned().collect();
                    self.shelf(ui, pad, "", "From Your Library", &lib);
                    return;
                }
                Some(Err(e)) => {
                    let e = e.clone();
                    ui.horizontal(|ui| {
                        ui.add_space(pad);
                        ui.label(egui::RichText::new(format!("Search failed: {e}")).color(sub));
                    });
                    return;
                }
                Some(Ok(r)) => r.clone(),
            };
            if res.tracks.is_empty() && res.cards.is_empty() {
                ui.horizontal(|ui| {
                    ui.add_space(pad);
                    ui.label(egui::RichText::new(format!("No results found for \"{}\"", self.search_q.trim())).font(bold(20.0)));
                });
                return;
            }
            // What to show: everything, or one kind of result.
            let text = self.c("text");
            ui.horizontal(|ui| {
                ui.add_space(pad);
                ui.spacing_mut().item_spacing.x = 8.0;
                let el = self.c("main-elevated");
                for (i, label) in ["All", "Songs", "Albums", "Artists", "Playlists"].iter().enumerate() {
                    if chip(ui, label, self.search_tab == i as u8, el, text, text).clicked() {
                        self.search_tab = i as u8;
                    }
                }
            });
            ui.add_space(20.0);
            let tab = self.search_tab;
            if tab <= 1 {
                let songs: Vec<Track> = if tab == 1 { res.tracks.clone() } else { res.tracks.iter().take(8).cloned().collect() };
                if tab == 1 || !songs.is_empty() {
                    ui.horizontal(|ui| {
                        ui.add_space(pad);
                        ui.label(egui::RichText::new("Songs").font(bold(24.0)));
                    });
                    ui.add_space(8.0);
                    if songs.is_empty() {
                        ui.horizontal(|ui| {
                            ui.add_space(pad);
                            ui.label(egui::RichText::new(format!("No songs for \"{}\"", self.search_q.trim())).color(sub));
                        });
                    } else {
                        self.track_table(ui, pad, &songs, "", true, false, false);
                    }
                    ui.add_space(24.0);
                }
            }
            let cats: &[(&str, &str)] = match tab {
                2 => &[("Albums", "album")],
                3 => &[("Artists", "artist")],
                4 => &[("Playlists", "playlist")],
                _ => &[("Artists", "artist"), ("Albums", "album"), ("Playlists", "playlist")],
            };
            for (title, kind) in cats {
                let items: Vec<Card> = res.cards.iter().filter(|c| c.kind == *kind).cloned().collect();
                if items.is_empty() {
                    if tab != 0 {
                        ui.horizontal(|ui| {
                            ui.add_space(pad);
                            ui.label(egui::RichText::new(format!("No {} for \"{}\"", title.to_lowercase(), self.search_q.trim())).color(sub));
                        });
                    }
                    continue;
                }
                self.shelf(ui, pad, "", title, &items);
            }
        });
    }

}

const COLLECTION_SORTS: [(&str, &str); 6] = [
    ("", "Original order"),
    ("title", "Title"),
    ("artist", "Artist"),
    ("album", "Album"),
    ("added", "Date added"),
    ("duration", "Duration"),
];

fn collection_sort_key(sort: &str) -> &'static str {
    match sort {
        "title" => "title",
        "artist" => "artist",
        "album" => "album",
        "added" => "added",
        "duration" => "duration",
        _ => "",
    }
}

fn collection_sort_label(sort: &str) -> &'static str {
    let key = collection_sort_key(sort);
    COLLECTION_SORTS.iter().find(|(k, _)| *k == key).map(|(_, label)| *label).unwrap_or("Original order")
}

fn track_artist_names(t: &Track) -> String {
    t.artists.iter().map(|a| a.name.as_str()).filter(|n| !n.is_empty()).collect::<Vec<_>>().join(", ").to_lowercase()
}

/// Sort a collection track list locally. Unknown or empty keys keep the original order. Ties keep
/// their input order (stable sort); an empty Date added value stays at the end in both directions.
fn sort_collection_tracks(tracks: &[Track], sort: &str, desc: bool) -> Vec<Track> {
    let key = collection_sort_key(sort);
    if key.is_empty() {
        return tracks.to_vec();
    }
    let mut out = tracks.to_vec();
    out.sort_by(|a, b| {
        use std::cmp::Ordering;
        match key {
            "title" => {
                let ord = a.name.to_lowercase().cmp(&b.name.to_lowercase());
                if desc { ord.reverse() } else { ord }
            }
            "artist" => {
                let ord = track_artist_names(a).cmp(&track_artist_names(b));
                if desc { ord.reverse() } else { ord }
            }
            "album" => {
                let ord = a.album.name.to_lowercase().cmp(&b.album.name.to_lowercase());
                if desc { ord.reverse() } else { ord }
            }
            "added" => match (a.added.is_empty(), b.added.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                _ => if desc { b.added.cmp(&a.added) } else { a.added.cmp(&b.added) },
            },
            "duration" => {
                let ord = a.ms.partial_cmp(&b.ms).unwrap_or(Ordering::Equal);
                if desc { ord.reverse() } else { ord }
            }
            _ => Ordering::Equal,
        }
    });
    out
}

/// The public Spotify link for an album or artist page.
fn page_link(uri: &str, kind: &str) -> Option<String> {
    if kind != "album" && kind != "artist" {
        return None;
    }
    let id = uri.strip_prefix(&format!("spotify:{kind}:"))?;
    if id.is_empty() {
        return None;
    }
    Some(format!("https://open.spotify.com/{kind}/{id}"))
}

/// The Spotify embed iframe for an album or artist page.
fn page_embed(uri: &str, kind: &str) -> Option<String> {
    let link = page_link(uri, kind)?;
    Some(format!("<iframe src=\"https://open.spotify.com/embed/{kind}/{}\" width=\"100%\" height=\"352\" frameborder=\"0\" allow=\"autoplay; clipboard-write; encrypted-media; fullscreen; picture-in-picture\" loading=\"lazy\"></iframe>", link.rsplit('/').next().unwrap_or("")))
}

/// Whether a track matches the collection filter: title, artists or album, case-insensitive.
fn track_matches_filter(track: &Track, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return true;
    }
    track.name.to_lowercase().contains(&q)
        || track.album.name.to_lowercase().contains(&q)
        || track.artists.iter().any(|a| a.name.to_lowercase().contains(&q))
}

/// The edit command that duplicates a playlist under its own name plus " (copy)".
fn duplicate_playlist_edit(uri: &str, name: &str) -> (&'static str, serde_json::Value, String) {
    ("duplicatePlaylist", json!({"uri": uri, "name": name}), format!("Duplicated {name}"))
}

/// The click action of a collection page's Save pill: Some(true) saves, Some(false) removes.
/// None means no action: an own playlist that is saved only shows "Saved", because removing it
/// from Your Library takes it out of the library. Other playlists toggle both ways.
fn collection_save_action(own_playlist: bool, saved: bool) -> Option<bool> {
    if own_playlist && saved {
        None
    } else {
        Some(!saved)
    }
}

/// A quiet pill that shows state and takes no clicks (an own playlist's "Saved").
/// Hover overlay on an editable own playlist cover. Returns true when Choose photo is clicked.
fn cover_choose_button(ui: &mut Ui, uri: &str, img: Rect) -> bool {
    if !ui.rect_contains_pointer(img) { return false; }
    let p = ui.painter().clone();
    p.rect_filled(img, 6.0, Color32::from_black_alpha(150));
    let galley = p.layout_no_wrap("Choose photo".into(), bold(13.0), Color32::WHITE);
    let icon_size: f32 = 16.0;
    let gap: f32 = 8.0;
    let content_w = icon_size + gap + galley.size().x;
    let btn_size = vec2((content_w + 28.0).min((img.width() - 16.0).max(60.0)), 38.0);
    let btn = Rect::from_center_size(img.center(), btn_size);
    let resp = ui.interact(btn, ui.scope_id().with(("playlist-cover-choose", uri)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let fill = if resp.hovered() { Color32::from_white_alpha(58) } else { Color32::from_white_alpha(36) };
    p.rect_filled(btn, 19.0, fill);
    p.rect_stroke(btn, 19.0, Stroke::new(1.0, Color32::from_white_alpha(135)), egui::StrokeKind::Inside);
    let left = btn.center().x - content_w / 2.0;
    icons::paint(&p, Rect::from_min_size(pos2(left, btn.center().y - icon_size / 2.0), Vec2::splat(icon_size)), Icon::Image, Color32::WHITE);
    p.galley(pos2(left + icon_size + gap, btn.center().y - galley.size().y / 2.0), galley, Color32::WHITE);
    resp.clicked()
}

fn status_pill(ui: &mut Ui, label: &str, fill: Color32, fg: Color32, outline: Option<Color32>) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(label.to_string(), bold(14.0), fg);
    let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 32.0, 36.0), Sense::hover());
    ui.painter().rect_filled(rect, 18.0, fill);
    if let Some(o) = outline {
        ui.painter().rect_stroke(rect, 18.0, Stroke::new(1.0, o), egui::StrokeKind::Inside);
    }
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, bold(14.0), fg);
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_a_playlist_resyncs_and_refreshes_changed_tracks_in_place() {
        use crate::bridge::{Bridge, Cmd, Collection, Evt};
        let ctx = egui::Context::default();
        let mut app = TonApp::test_app(&ctx);
        app.mixes.account = "A".into();
        let (cmd_tx, cmd_rx) = std::sync::mpsc::channel();
        let (evt_tx, evt_rx) = std::sync::mpsc::channel();
        app.bridge = Bridge { tx: cmd_tx, rx: evt_rx };
        let uri = "spotify:playlist:aaaaaaaaaaaaaaaaaaaaaa";
        let one = Track { uri: "spotify:track:one".into(), name: "One".into(), ..Default::default() };
        let two = Track { uri: "spotify:track:two".into(), name: "Two".into(), ..Default::default() };
        let three = Track { uri: "spotify:track:three".into(), name: "Three".into(), ..Default::default() };
        app.pages.insert(uri.into(), PageData::Ready(Collection {
            ctx: uri.into(), source_account: "A".into(), name: "Old title".into(),
            img: "https://old.example/cover.jpg".into(), own: true, editable: true,
            tracks: vec![one.clone()], ..Default::default()
        }));
        app.library.push(Card { uri: uri.into(), kind: "playlist".into(), name: "Old title".into(),
            img: "https://old.example/cover.jpg".into(), own: true, edit: true, custom_img: true, ..Default::default() });
        app.go_now(Route::Open(uri.into()));
        app.go_now(Route::Open(uri.into()));
        let cmds = cmd_rx.try_iter().collect::<Vec<_>>();
        assert_eq!(cmds.len(), 2);
        assert!(cmds.iter().all(|c| matches!(c, Cmd::PlaylistRefresh(u) if u == uri)));
        assert!(matches!(app.pages.get(uri), Some(PageData::Ready(c)) if c.tracks.len() == 1));
        let new_img = "https://new.example/cover.jpg";
        app.images.fixture_loading(new_img);
        evt_tx.send(Evt::PlaylistRefresh(uri.into(), Ok(Collection {
            ctx: uri.into(), source_account: "A".into(), name: "Old title".into(),
            img: new_img.into(), own: true, editable: true, custom_img: true,
            tracks: vec![one.clone()], ..Default::default()
        }))).unwrap();
        app.pump(&ctx);
        // Keep the old cover visible until the replacement image is ready.
        assert!(matches!(app.pages.get(uri), Some(PageData::Ready(c)) if c.img == "https://old.example/cover.jpg" && c.tracks.len() == 1));
        // The sidebar card follows the refreshed cover without reloading the library.
        assert_eq!(app.library[0].img, new_img);
        assert!(app.library[0].custom_img);
        assert!(!cmd_rx.try_iter().any(|c| matches!(c, Cmd::Library)));
        app.images.fixture_cover(&ctx, new_img);
        app.pump(&ctx);
        match app.pages.get(uri) {
            Some(PageData::Ready(c)) => {
                assert_eq!(c.img, new_img);
                assert_eq!(c.tracks.len(), 1);
            }
            _ => panic!("page must stay open while its metadata refreshes"),
        }
        // A same-count replacement (one song swapped on the phone) still refreshes in place.
        evt_tx.send(Evt::PlaylistRefresh(uri.into(), Ok(Collection {
            ctx: uri.into(), source_account: "A".into(), name: "Old title".into(),
            img: new_img.into(), own: true, editable: true,
            tracks: vec![one.clone(), three.clone()], ..Default::default()
        }))).unwrap();
        app.pump(&ctx);
        match app.pages.get(uri) {
            Some(PageData::Ready(c)) => {
                assert_eq!(c.tracks.len(), 2);
                assert_eq!(c.tracks[1].name, "Three");
                assert_eq!(c.img, new_img);
            }
            _ => panic!("page must stay open while its tracks refresh"),
        }
        // An unchanged track list keeps the current rows instead of replacing them.
        evt_tx.send(Evt::PlaylistRefresh(uri.into(), Ok(Collection {
            ctx: uri.into(), source_account: "A".into(), name: "Old title".into(),
            img: new_img.into(), own: true, editable: true,
            tracks: vec![one.clone(), Track { uri: "spotify:track:three".into(), name: "Three (fresh metadata)".into(), ..Default::default() }],
            ..Default::default()
        }))).unwrap();
        app.pump(&ctx);
        assert!(matches!(app.pages.get(uri), Some(PageData::Ready(c)) if c.tracks.len() == 2 && c.tracks[1].name == "Three"));
        // A track added elsewhere is merged without hiding the page or reloading everything.
        evt_tx.send(Evt::PlaylistRefresh(uri.into(), Ok(Collection {
            ctx: uri.into(), source_account: "A".into(), name: "Old title".into(),
            img: new_img.into(), own: true, editable: true,
            tracks: vec![one, two, three], ..Default::default()
        }))).unwrap();
        app.pump(&ctx);
        match app.pages.get(uri) {
            Some(PageData::Ready(c)) => {
                assert_eq!(c.tracks.len(), 3);
                assert_eq!(c.tracks[1].name, "Two");
                assert_eq!(c.img, new_img);
            }
            _ => panic!("page must stay open while its tracks refresh"),
        }
        assert!(!cmd_rx.try_iter().any(|c| matches!(c, Cmd::Open(_))));
        // A stale or failed refresh must not replace the open page.
        app.apply_playlist_refresh(uri, Ok(Collection { source_account: "B".into(), img: "https://wrong.example/cover.jpg".into(), ..Default::default() }));
        app.apply_playlist_refresh(uri, Err("offline".into()));
        assert!(matches!(app.pages.get(uri), Some(PageData::Ready(c)) if c.img == new_img && c.tracks.len() == 3));
        assert_eq!(app.library[0].img, new_img);
    }

    #[test]
    fn opening_a_playlist_page_syncs_the_sidebar_thumbnail_without_library_reload() {
        use crate::bridge::{Bridge, Cmd, Collection, Evt};
        let ctx = egui::Context::default();
        let mut app = TonApp::test_app(&ctx);
        app.mixes.account = "A".into();
        let (cmd_tx, cmd_rx) = std::sync::mpsc::channel();
        let (evt_tx, evt_rx) = std::sync::mpsc::channel();
        app.bridge = Bridge { tx: cmd_tx, rx: evt_rx };
        let uri = "spotify:playlist:aaaaaaaaaaaaaaaaaaaaaa";
        app.library.push(Card { uri: uri.into(), kind: "playlist".into(), name: "Fresh".into(),
            img: "https://old.example/cover.jpg".into(), own: true, edit: true, ..Default::default() });
        evt_tx.send(Evt::Page(uri.into(), Ok(Collection {
            ctx: uri.into(), source_account: "A".into(), name: "Fresh".into(),
            img: "https://new.example/cover.jpg".into(), own: true, editable: true, custom_img: true,
            ..Default::default()
        }))).unwrap();
        app.pump(&ctx);
        assert_eq!(app.library[0].img, "https://new.example/cover.jpg");
        assert!(app.library[0].custom_img);
        assert!(matches!(app.pages.get(uri), Some(PageData::Ready(c)) if c.img == "https://new.example/cover.jpg"));
        assert!(!cmd_rx.try_iter().any(|c| matches!(c, Cmd::Library)));
    }

    #[test]
    fn an_own_playlist_has_no_remove_action() {
        // Own playlist in Your Library: quiet Saved status, no click action at all.
        assert_eq!(collection_save_action(true, true), None);
        // Own playlist outside Your Library: only Save, never a remove path.
        assert_eq!(collection_save_action(true, false), Some(true));
        // Someone else's playlist keeps the normal Save/Saved toggle.
        assert_eq!(collection_save_action(false, false), Some(true));
        assert_eq!(collection_save_action(false, true), Some(false));
    }

    #[test]
    fn the_playlist_filter_matches_title_artists_and_album_case_insensitively() {
        let t = Track {
            uri: "spotify:track:p".into(),
            name: "Pressure".into(),
            artists: vec![crate::bridge::Named { name: "MIESS".into(), uri: "spotify:artist:m".into() }],
            album: crate::bridge::Named { name: "Night Drive".into(), uri: "spotify:album:n".into() },
            ..Default::default()
        };
        assert!(track_matches_filter(&t, ""));
        assert!(track_matches_filter(&t, "  "));
        assert!(track_matches_filter(&t, "press"));
        assert!(track_matches_filter(&t, "MIESS"));
        assert!(track_matches_filter(&t, "drive"));
        assert!(track_matches_filter(&t, "NIGHT"));
        assert!(!track_matches_filter(&t, "nothing"));
    }

    #[test]
    fn duplicating_a_playlist_sends_its_uri_and_name() {
        let (op, arg, done) = duplicate_playlist_edit("spotify:playlist:mine", "Happy HxH");
        assert_eq!(op, "duplicatePlaylist");
        assert_eq!(arg, json!({"uri": "spotify:playlist:mine", "name": "Happy HxH"}));
        assert_eq!(done, "Duplicated Happy HxH");
    }

    #[test]
    fn a_narrow_collection_header_picks_a_title_size_that_clears_the_meta_line() {
        // Width a 72 px name needs on one line: 600 px. A narrow centre offers 260 px, so 72 px
        // used to wrap; 48 px or 32 px keeps it on one line and above the meta line.
        let fits = |size: f32| size * 8.0 <= 260.0;
        assert_eq!(TonApp::header_title_size(fits), 32.0);
        assert!(TonApp::header_title_size(|size| size * 8.0 <= 400.0) == 48.0);
        assert!(TonApp::header_title_size(|size| size * 8.0 <= 600.0) == 72.0);
        // Even when nothing fits, the fallback is 32 px, whose two lines end above the meta line.
        assert_eq!(TonApp::header_title_size(|_| false), 32.0);
    }

    fn collect_text_pos(shape: &egui::Shape, out: &mut Vec<(String, egui::Pos2)>) {
        match shape {
            egui::Shape::Text(t) => {
                let size = t.galley.size();
                out.push((t.galley.text().to_string(), t.pos + egui::vec2(size.x * 0.5, size.y * 0.5)));
            }
            egui::Shape::Vec(v) => {
                for s in v {
                    collect_text_pos(s, out);
                }
            }
            _ => {}
        }
    }

    fn playlist_with_recommendations(ctx: &egui::Context) -> (TonApp, std::sync::mpsc::Receiver<crate::bridge::Cmd>) {
        use crate::bridge::{Named, Bridge, Card};
        use crate::recommend::{AudioFit, RecCandidate, RecPayload, SeedAudio};
        let mut app = TonApp::test_app(ctx);
        let (cmd_tx, cmd_rx) = std::sync::mpsc::channel();
        let (_evt_tx, evt_rx) = std::sync::mpsc::channel();
        app.bridge = Bridge { tx: cmd_tx, rx: evt_rx };
        let uri = "spotify:playlist:p";
        app.library = vec![Card { kind: "playlist".into(), uri: uri.into(), name: "Night Drive".into(), edit: true, own: true, ..Default::default() }];
        let mut page = Collection::default();
        page.ctx = uri.into();
        page.name = "Night Drive".into();
        page.own = true;
        page.tracks = vec![Track {
            uri: "spotify:track:pressure".into(),
            name: "Pressure".into(),
            artists: vec![Named { name: "MIESS".into(), uri: "spotify:artist:miess".into() }],
            album: Named { name: "Night Drive".into(), uri: "spotify:album:n".into() },
            ms: 200_000.0,
            ..Default::default()
        }];
        app.pages.insert(uri.into(), PageData::Ready(page.clone()));
        let payload = RecPayload {
            source: "spotify".into(),
            candidates: vec![RecCandidate {
                track: Track {
                    uri: "spotify:track:next".into(),
                    name: "Night Signal".into(),
                    artists: vec![Named { name: "MIESS".into(), uri: "spotify:artist:miess".into() }],
                    album: Named { name: "After Hours".into(), uri: "spotify:album:a".into() },
                    ms: 205_000.0,
                    ..Default::default()
                },
                source: "spotify".into(),
                audio: Some(AudioFit { tempo: 124.0, energy: 0.8, mood: 0.7 }),
            }],
            seed_audio: vec![
                SeedAudio { uri: "spotify:track:s1".into(), fit: AudioFit { tempo: 122.0, energy: 0.78, mood: 0.7 } },
                SeedAudio { uri: "spotify:track:s2".into(), fit: AudioFit { tempo: 125.0, energy: 0.8, mood: 0.7 } },
                SeedAudio { uri: "spotify:track:s3".into(), fit: AudioFit { tempo: 123.0, energy: 0.8, mood: 0.7 } },
            ],
            seed_total: 4,
        };
        let set = crate::recommend::build_recommendations(&page.tracks, &payload);
        assert!(set.using_audio && set.items.len() == 1, "expected one audio-backed suggestion");
        app.recs.insert(uri.into(), RecCacheEntry {
            fingerprint: crate::recommend::playlist_fingerprint(&page.tracks),
            state: RecState::Ready(set),
        });
        (app, cmd_rx)
    }

    #[test]
    fn a_playlist_shows_suggestions_with_reasons_and_both_add_buttons_work() {
        use crate::bridge::Cmd;
        use egui::{Event, PointerButton, Pos2, RawInput};
        let ctx = egui::Context::default();
        let (mut app, cmd_rx) = playlist_with_recommendations(&ctx);
        let uri = "spotify:playlist:p";
        let mut time = 0.0;
        let mut frame = |events: Vec<Event>, app: &mut TonApp| {
            time += 0.1;
            let mut raw = RawInput::default();
            raw.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 1600.0)));
            raw.time = Some(time);
            raw.events = events;
            ctx.run_ui(raw, |ui| app.collection_page(ui, uri))
        };
        let first = frame(vec![], &mut app);
        let out = frame(vec![], &mut app);
        let _ = first;
        let mut labels: Vec<String> = Vec::new();
        let mut items = Vec::new();
        for clipped in &out.shapes {
            collect_text_pos(&clipped.shape, &mut items);
        }
        labels.extend(items.iter().map(|(t, _)| t.clone()));
        assert!(labels.iter().any(|l| l == "Recommended for this playlist"), "section title missing: {labels:?}");
        assert!(labels.iter().any(|l| l.contains("audio analysis") && l.contains("tempo")), "audio basis missing: {labels:?}");
        assert!(labels.iter().any(|l| l == "Night Signal"), "suggestion title missing: {labels:?}");
        assert!(labels.iter().any(|l| l.contains("More from MIESS") && l.contains("Tempo close")), "visible reasons missing: {labels:?}");

        let mut click = |label: &str, app: &mut TonApp| -> bool {
            frame(vec![], app);
            let out = frame(vec![], app);
            let mut items = Vec::new();
            for clipped in &out.shapes {
                collect_text_pos(&clipped.shape, &mut items);
            }
            let Some(p) = items.iter().find(|(t, _)| t == label).map(|(_, p)| *p) else { return false; };
            for _ in 0..8 {
                frame(vec![Event::PointerMoved(p)], app);
            }
            frame(vec![Event::PointerButton { pos: p, button: PointerButton::Primary, pressed: true, modifiers: Default::default() }], app);
            frame(vec![Event::PointerButton { pos: p, button: PointerButton::Primary, pressed: false, modifiers: Default::default() }], app);
            frame(vec![Event::PointerMoved(p)], app);
            true
        };
        assert!(click("Add to queue", &mut app), "Add to queue button was not drawn");
        let sent: Vec<_> = cmd_rx.try_iter().collect();
        assert!(sent.iter().any(|c| matches!(c, Cmd::Control("queue", v) if *v == json!("spotify:track:next"))), "queue command not sent: {sent:?}");

        assert!(click("Add to playlist", &mut app), "Add to playlist button was not drawn");
        let sent: Vec<_> = cmd_rx.try_iter().collect();
        assert!(
            sent.iter().any(|c| matches!(c, Cmd::Edit { op, arg, .. } if *op == "addTo" && arg["playlist"] == "spotify:playlist:p" && arg["uris"] == json!(["spotify:track:next"]))),
            "addTo playlist command not sent: {sent:?}"
        );
    }

    #[test]
    fn playlist_header_is_clean_and_both_menu_entry_points_act_on_the_displayed_playlist() {
        use egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput};
        const URI: &str = "spotify:playlist:aaaaaaaaaaaaaaaaaaaaaa";
        const URL: &str = "https://open.spotify.com/playlist/aaaaaaaaaaaaaaaaaaaaaa";
        for (secondary, own, editable, custom) in [(true, false, false, false), (false, true, true, false), (true, true, false, false), (false, true, true, true)] {
            let ctx = egui::Context::default();
            let mut app = TonApp::test_app(&ctx);
            app.mixes.identify("synthetic-account");
            let (tx, rx) = std::sync::mpsc::channel();
            app.bridge.tx = tx;
            app.library.push(Card { uri: URI.into(), kind: "playlist".into(), name: "Synthetic header".into(),
                own, ..Default::default() });
            let page = Collection { ctx: URI.into(), name: "Synthetic header".into(), own, editable, custom_img: custom, ..Default::default() };
            app.pages.insert(URI.into(), PageData::Ready(page));
            let mut now = 0.;
            let mut frame = |app: &mut TonApp, events: Vec<Event>| {
                now += 0.1;
                let output = ctx.run_ui(RawInput {
                    time: Some(now), screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1120., 800.))),
                    events, ..Default::default()
                }, |ui| app.collection_page(ui, URI));
                let mut labels = vec![];
                for clipped in &output.shapes { collect_text_pos(&clipped.shape, &mut labels); }
                (labels, output.platform_output.commands)
            };
            let pos = |labels: &[(String, Pos2)], label: &str| {
                labels.iter().find(|(t,_)| t == label).unwrap_or_else(|| panic!("missing {label:?}: {labels:?}")).1
            };
            let visible = |labels: &[(String, Pos2)], label: &str| labels.iter().any(|(t,_)| t==label);
            frame(&mut app, vec![]);
            let (base, _) = frame(&mut app, vec![]);
            assert!(visible(&base, "Saved"));
            assert!(!visible(&base, "Pin in Your Library") && !visible(&base, "Open playlist on Spotify"));
            let anchor = pos(&base, if secondary {"Synthetic header"} else {"•••"});
            let btn = if secondary { PointerButton::Secondary } else { PointerButton::Primary };
            let open = |app: &mut TonApp, frame: &mut dyn FnMut(&mut TonApp,Vec<Event>)->(Vec<(String, Pos2)>, Vec<egui::OutputCommand>)| {
                frame(app, vec![Event::PointerMoved(anchor)]);
                for pressed in [true,false] { frame(app, vec![Event::PointerButton{pos:anchor,button:btn,pressed,modifiers:Default::default()}]); }
                frame(app, vec![]); frame(app, vec![]).0
            };
            let menu = open(&mut app, &mut frame);
            for s in ["Pin in Your Library","Open playlist on Spotify","Copy link","Make a duplicate"] {
                assert!(visible(&menu,s), "entry={secondary}, missing {s}: {menu:?}");
            }
            assert!(!visible(&menu,"Rename"), "Rename lives in the Edit details dialog");
            assert_eq!(visible(&menu,"Delete"),own);
            assert_eq!(visible(&menu,"Edit details"), own && editable, "Edit details only for own editable playlists");
            assert!(!visible(&menu,"Change image") && !visible(&menu,"Remove photo"), "image actions live in the Edit details dialog");
            let pin = pos(&menu, "Pin in Your Library");
            frame(&mut app, vec![Event::PointerMoved(pin)]);
            for pressed in [true,false] { frame(&mut app, vec![Event::PointerButton{pos:pin,button:PointerButton::Primary,pressed,modifiers:Default::default()}]); }
            let card = app.library[0].clone();
            assert!(app.sidebar_pinned(&card), "context menu pin did not apply");
            assert!(visible(&open(&mut app,&mut frame), "Unpin from Your Library"));
            let key = |k,pressed| Event::Key{key:k,physical_key:Some(k),pressed,repeat:false,modifiers:Modifiers::ALT};
            let (_,commands)=frame(&mut app,vec![key(Key::O,true)]);
            assert_eq!(commands.iter().filter(|c| matches!(c,egui::OutputCommand::OpenUrl(u) if u.url==URL)).count(), 1);
            // The identical shortcut outside the menu must never launch a browser.
            frame(&mut app, vec![key(Key::O,false)]);
            let (_,closed)=frame(&mut app,vec![key(Key::O,true)]);
            assert!(!closed.iter().any(|c| matches!(c,egui::OutputCommand::OpenUrl(_))));
            assert!(!rx.try_iter().any(|c| matches!(c,Cmd::Edit{..}|Cmd::Control(..)|Cmd::Play{..})),
                "pin and external link must not edit a Spotify account or start playback");
        }
    }

    #[test]
    fn own_playlist_cover_shows_and_clicks_choose_photo_on_hover_only() {
        use egui::{Event, Pos2, RawInput};
        const PLAYLIST: &str = "spotify:playlist:aaaaaaaaaaaaaaaaaaaaaa";
        const ALBUM: &str = "spotify:album:aaaaaaaaaaaaaaaaaaaaaa";
        for (uri, own, editable, custom) in [(PLAYLIST, false, false, false), (PLAYLIST, true, false, true), (PLAYLIST, true, true, false), (PLAYLIST, true, true, true), (ALBUM, false, false, false)] {
            let ctx = egui::Context::default();
            let mut app = TonApp::test_app(&ctx);
            let kind = if uri == PLAYLIST { "playlist" } else { "album" };
            app.library.push(Card { uri: uri.into(), kind: kind.into(), name: "Synthetic header".into(), own, ..Default::default() });
            app.pages.insert(uri.into(), PageData::Ready(Collection {
                ctx: uri.into(), name: "Synthetic header".into(), own, editable, custom_img: custom, ..Default::default()
            }));
            let mut now = 0.;
            let mut frame = |events: Vec<Event>, app: &mut TonApp| -> Vec<String> {
                now += 0.1;
                let out = ctx.run_ui(RawInput {
                    time: Some(now), screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1120., 800.))),
                    events, ..Default::default()
                }, |ui| app.collection_page(ui, uri));
                let mut labels = Vec::new();
                for clipped in &out.shapes { collect_text_pos(&clipped.shape, &mut labels); }
                labels.into_iter().map(|(t, _)| t).collect()
            };
            frame(vec![], &mut app);
            frame(vec![], &mut app);
            let pos = Pos2::new(140.0, 140.0);
            for _ in 0..3 { frame(vec![Event::PointerMoved(pos)], &mut app); }
            let labels = frame(vec![], &mut app);
            let expected = own && editable && uri == PLAYLIST;
            let shown = labels.iter().any(|l| l == "Choose photo");
            let shown_remove = labels.iter().any(|l| l == "Remove photo");
            assert_eq!(shown, expected, "{uri} own={own} editable={editable}: {labels:?}");
            assert!(!shown_remove, "Remove photo moved to the Edit details dialog");
            if expected {
                frame(vec![Event::PointerMoved(pos)], &mut app);
                let press = Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE };
                let release = Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE };
                frame(vec![press], &mut app);
                frame(vec![release], &mut app);
                assert!(app.notice.as_ref().is_some_and(|(m, _)| m.contains("Choose photo") && m.contains(uri)), "clicking Choose photo must start the image flow");
                // Clicking the cover outside the hover button opens Edit details; other playlists stay closed.
                let corner = Pos2::new(50.0, 50.0);
                frame(vec![Event::PointerMoved(corner)], &mut app);
                let press = Event::PointerButton { pos: corner, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE };
                let release = Event::PointerButton { pos: corner, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE };
                frame(vec![press], &mut app);
                frame(vec![release], &mut app);
                let draft = app.edit_details.as_ref().expect("cover click must open Edit details");
                assert_eq!(draft.uri, uri);
                assert_eq!(draft.name, "Synthetic header");
                assert!(!draft.published, "private playlists start with Make public");
            } else {
                let corner = Pos2::new(50.0, 50.0);
                frame(vec![Event::PointerMoved(corner)], &mut app);
                let press = Event::PointerButton { pos: corner, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE };
                let release = Event::PointerButton { pos: corner, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE };
                frame(vec![press], &mut app);
                frame(vec![release], &mut app);
                assert!(app.edit_details.is_none(), "no Edit details for other people's or non-editable playlists");
            }
        }
    }

    #[test]
    fn edit_details_dialog_prefills_fields_and_saves_or_cancels_without_side_effects() {
        use crate::bridge::{Bridge, Cmd};
        use egui::{Event, Pos2, RawInput};
        const URI: &str = "spotify:playlist:mine";
        let ctx = egui::Context::default();
        let mut app = TonApp::test_app(&ctx);
        app.mixes.identify("synthetic-account");
        let (tx, rx) = std::sync::mpsc::channel();
        let (_evt_tx, evt_rx) = std::sync::mpsc::channel();
        app.bridge = Bridge { tx, rx: evt_rx };
        let page = Collection { ctx: URI.into(), name: "Road trip".into(), desc: "Old description".into(), own: true, editable: true, custom_img: true, published: true, ..Default::default() };
        app.pages.insert(URI.into(), PageData::Ready(page.clone()));
        app.open_edit_details(URI, &page);
        let draft = app.edit_details.as_ref().expect("dialog draft");
        assert_eq!((draft.name.as_str(), draft.description.as_str(), draft.published), ("Road trip", "Old description", true));
        let mut now = 0.;
        let mut dialog_frame = |app: &mut TonApp, events: Vec<Event>| -> (Vec<(String, Pos2)>, Vec<egui::OutputCommand>) {
            now += 0.1;
            let out = ctx.run_ui(RawInput { time: Some(now), screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1120., 800.))), events, ..Default::default() }, |_ui| app.edit_details_dialog(&ctx));
            let mut labels = Vec::new();
            for clipped in &out.shapes { collect_text_pos(&clipped.shape, &mut labels); }
            (labels, out.platform_output.commands)
        };
        dialog_frame(&mut app, vec![]);
        let (labels, _) = dialog_frame(&mut app, vec![]);
        let visible = |l: &str| labels.iter().any(|(t, _)| t == l);
        for want in ["Edit details", "Road trip", "Old description", "Make private", "Change photo", "Remove photo", "Save", "Cancel"] {
            assert!(visible(want), "missing {want:?}: {labels:?}");
        }
        assert!(app.edit_details.is_some(), "rendering the dialog must keep the draft");
        // An empty name disables Save and keeps the dialog open.
        app.edit_details.as_mut().unwrap().name = "   ".into();
        let (empty_labels, _) = dialog_frame(&mut app, vec![]);
        let disabled_save = empty_labels.iter().find(|(t, _)| t == "Save").expect("Save button").1;
        dialog_frame(&mut app, vec![Event::PointerMoved(disabled_save)]);
        for pressed in [true, false] {
            dialog_frame(&mut app, vec![Event::PointerButton { pos: disabled_save, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }]);
        }
        dialog_frame(&mut app, vec![]);
        assert!(app.edit_details.is_some(), "empty name must not close the dialog");
        assert!(!rx.try_iter().any(|c| matches!(c, Cmd::Edit { .. })), "empty name must not save");
        // Change photo and Remove photo run from the dialog and keep the draft open.
        app.edit_details.as_mut().unwrap().name = "Unsaved draft".into();
        let change_pos = labels.iter().find(|(t, _)| t == "Change photo").expect("Change photo button").1;
        dialog_frame(&mut app, vec![Event::PointerMoved(change_pos)]);
        for pressed in [true, false] {
            dialog_frame(&mut app, vec![Event::PointerButton { pos: change_pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }]);
        }
        dialog_frame(&mut app, vec![]);
        assert_eq!(app.edit_details.as_ref().expect("dialog stays open").name, "Unsaved draft");
        assert!(app.notice.as_ref().is_some_and(|(m, _)| m.contains("Choose photo") && m.contains(URI)));
        let (labels, _) = dialog_frame(&mut app, vec![]);
        let remove_pos = labels.iter().find(|(t, _)| t == "Remove photo").expect("Remove photo button").1;
        dialog_frame(&mut app, vec![Event::PointerMoved(remove_pos)]);
        for pressed in [true, false] {
            dialog_frame(&mut app, vec![Event::PointerButton { pos: remove_pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }]);
        }
        dialog_frame(&mut app, vec![]);
        assert_eq!(app.edit_details.as_ref().expect("dialog stays open").name, "Unsaved draft");
        assert!(app.notice.as_ref().is_some_and(|(m, _)| m.contains("Remove photo") && m.contains(URI)));
        assert!(!rx.try_iter().any(|c| matches!(c, Cmd::Edit { .. })), "image action clicks are not details saves");
        // Cancel discards edits and sends nothing.
        app.edit_details.as_mut().unwrap().name = "Discarded".into();
        let cancel_pos = labels.iter().find(|(t, _)| t == "Cancel").expect("Cancel button").1;
        dialog_frame(&mut app, vec![Event::PointerMoved(cancel_pos)]);
        for pressed in [true, false] {
            dialog_frame(&mut app, vec![Event::PointerButton { pos: cancel_pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }]);
        }
        dialog_frame(&mut app, vec![]);
        assert!(app.edit_details.is_none());
        assert!(!rx.try_iter().any(|c| matches!(c, Cmd::Edit { .. })), "cancel must not save");
        // Save sends only the changed fields and closes the dialog.
        app.open_edit_details(URI, &page);
        dialog_frame(&mut app, vec![]);
        dialog_frame(&mut app, vec![]);
        {
            let draft = app.edit_details.as_mut().unwrap();
            draft.name = "New name".into();
            draft.description = "New description".into();
            draft.published = false;
        }
        let (labels, _) = dialog_frame(&mut app, vec![]);
        assert!(labels.iter().any(|(t, _)| t == "Make public"), "visibility toggle flips for a public playlist: {labels:?}");
        let save_pos = labels.iter().find(|(t, _)| t == "Save").expect("Save button").1;
        dialog_frame(&mut app, vec![Event::PointerMoved(save_pos)]);
        for pressed in [true, false] {
            dialog_frame(&mut app, vec![Event::PointerButton { pos: save_pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }]);
        }
        dialog_frame(&mut app, vec![]);
        let sent: Vec<_> = rx.try_iter().collect();
        assert!(sent.iter().any(|c| matches!(c, Cmd::Edit { op, arg, .. } if *op == "editPlaylistDetails" && arg == &json!({"uri": URI, "name": "New name", "description": "New description", "published": false}))), "unexpected commands: {sent:?}");
        assert!(app.edit_details.is_none(), "Save closes the dialog");
    }

    #[test]
    fn edit_details_dialog_fits_a_narrow_window() {
        use crate::bridge::Bridge;
        use egui::{Pos2, RawInput};
        const URI: &str = "spotify:playlist:narrow";
        let ctx = egui::Context::default();
        let mut app = TonApp::test_app(&ctx);
        app.mixes.identify("synthetic-account");
        let (tx, _rx) = std::sync::mpsc::channel();
        let (_evt_tx, evt_rx) = std::sync::mpsc::channel();
        app.bridge = Bridge { tx, rx: evt_rx };
        let page = Collection { ctx: URI.into(), name: "Narrow playlist".into(), desc: "Fits".into(), own: true, editable: true, custom_img: true, published: true, ..Default::default() };
        app.pages.insert(URI.into(), PageData::Ready(page.clone()));
        app.open_edit_details(URI, &page);
        let mut now = 0.;
        let mut frame = |app: &mut TonApp| -> Vec<(String, Pos2)> {
            now += 0.1;
            let out = ctx.run_ui(RawInput { time: Some(now), screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420.0, 700.0))), ..Default::default() }, |_ui| app.edit_details_dialog(&ctx));
            let mut labels = Vec::new();
            for clipped in &out.shapes { collect_text_pos(&clipped.shape, &mut labels); }
            labels
        };
        frame(&mut app);
        let labels = frame(&mut app);
        for want in ["Edit details", "Change photo", "Remove photo", "Save", "Cancel"] {
            let (_, pos) = labels.iter().find(|(t, _)| t == want).unwrap_or_else(|| panic!("missing {want:?} in narrow dialog: {labels:?}"));
            assert!(pos.x >= 0.0 && pos.x < 420.0, "{want} outside narrow window: {pos:?}");
        }
        assert!(app.edit_details.is_some(), "narrow layout keeps the draft");
    }

    #[test]
    fn sidebar_playlist_menu_offers_edit_details_only_for_own_editable_playlists() {
        use crate::bridge::Bridge;
        use egui::{Pos2, RawInput};
        const URI: &str = "spotify:playlist:aaaaaaaaaaaaaaaaaaaaaa";
        for (own, editable) in [(true, true), (true, false), (false, false)] {
            let ctx = egui::Context::default();
            let mut app = TonApp::test_app(&ctx);
            app.mixes.identify("synthetic-account");
            let (tx, _rx) = std::sync::mpsc::channel();
            let (_evt_tx, evt_rx) = std::sync::mpsc::channel();
            app.bridge = Bridge { tx, rx: evt_rx };
            let card = Card { uri: URI.into(), kind: "playlist".into(), name: "Synthetic sidebar".into(), own, editable, custom_img: true, ..Default::default() };
            let mut now = 0.;
            let mut frame = |events: Vec<egui::Event>| -> Vec<String> {
                now += 0.1;
                let out = ctx.run_ui(RawInput { time: Some(now), screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1120., 800.))), events, ..Default::default() }, |ui| app.sidebar_context_menu(ui, &card));
                let mut labels = Vec::new();
                for clipped in &out.shapes { collect_text_pos(&clipped.shape, &mut labels); }
                labels.into_iter().map(|(t, _)| t).collect()
            };
            frame(vec![]);
            let labels = frame(vec![]);
            assert_eq!(labels.iter().any(|l| l == "Edit details"), own && editable, "own={own} editable={editable}: {labels:?}");
            assert!(!labels.iter().any(|l| l == "Rename"), "Rename lives in the Edit details dialog: {labels:?}");
            assert_eq!(labels.iter().any(|l| l == "Delete"), own, "own playlist menu: {labels:?}");
            assert!(!labels.iter().any(|l| l == "Change image" || l == "Remove photo"), "image actions moved to the Edit details dialog: {labels:?}");
        }
    }

    #[test]
    fn card_menu_replaces_rename_with_edit_details_for_own_editable_playlists() {
        use egui::{Pos2, RawInput};
        const URI: &str = "spotify:playlist:aaaaaaaaaaaaaaaaaaaaaa";
        for (own, editable) in [(true, true), (true, false), (false, false)] {
            let ctx = egui::Context::default();
            let mut app = TonApp::test_app(&ctx);
            let card = Card { uri: URI.into(), kind: "playlist".into(), name: "Card playlist".into(), own, editable, ..Default::default() };
            let mut now = 0.;
            let mut frame = |events: Vec<egui::Event>| -> Vec<String> {
                now += 0.1;
                let out = ctx.run_ui(RawInput { time: Some(now), screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1120., 800.))), events, ..Default::default() }, |ui| app.card_menu(ui, &card));
                let mut labels = Vec::new();
                for clipped in &out.shapes { collect_text_pos(&clipped.shape, &mut labels); }
                labels.into_iter().map(|(t, _)| t).collect()
            };
            frame(vec![]);
            let labels = frame(vec![]);
            assert!(!labels.iter().any(|l| l == "Rename"), "Rename lives in the Edit details dialog: {labels:?}");
            assert_eq!(labels.iter().any(|l| l == "Edit details"), own && editable, "own={own} editable={editable}: {labels:?}");
            assert!(labels.iter().any(|l| l == "Make a duplicate") && labels.iter().any(|l| l == "Delete") == own, "other playlist menu items stay: {labels:?}");
        }
    }

    #[test]
    fn edit_details_opens_from_playlist_menu_and_sidebar_menu() {
        use crate::bridge::{Bridge, Cmd};
        use egui::{Event, Pos2, RawInput};
        const URI: &str = "spotify:playlist:aaaaaaaaaaaaaaaaaaaaaa";
        // Playlist header menu: uses the loaded page and opens with its values.
        let ctx = egui::Context::default();
        let mut app = TonApp::test_app(&ctx);
        app.mixes.identify("synthetic-account");
        let (tx, _rx) = std::sync::mpsc::channel();
        let (_evt_tx, evt_rx) = std::sync::mpsc::channel();
        app.bridge = Bridge { tx, rx: evt_rx };
        let page = Collection { ctx: URI.into(), name: "Menu playlist".into(), desc: "From the page".into(), own: true, editable: true, custom_img: true, published: true, ..Default::default() };
        app.pages.insert(URI.into(), PageData::Ready(page));
        let mut now = 0.;
        let mut menu_frame = |app: &mut TonApp, events: Vec<Event>| -> (Vec<(String, Pos2)>, Vec<egui::OutputCommand>) {
            now += 0.1;
            let out = ctx.run_ui(RawInput { time: Some(now), screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1120., 800.))), events, ..Default::default() }, |ui| app.playlist_header_menu(ui, URI, "Menu playlist", Some(true), true));
            let mut labels = Vec::new();
            for clipped in &out.shapes { collect_text_pos(&clipped.shape, &mut labels); }
            (labels, out.platform_output.commands)
        };
        menu_frame(&mut app, vec![]);
        let (labels, _) = menu_frame(&mut app, vec![]);
        let details_pos = labels.iter().find(|(t, _)| t == "Edit details").expect("Edit details in playlist menu").1;
        menu_frame(&mut app, vec![Event::PointerMoved(details_pos)]);
        for pressed in [true, false] {
            menu_frame(&mut app, vec![Event::PointerButton { pos: details_pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }]);
        }
        menu_frame(&mut app, vec![]);
        let draft = app.edit_details.as_ref().expect("playlist menu opens Edit details");
        assert_eq!((draft.uri.as_str(), draft.name.as_str(), draft.description.as_str(), draft.published), (URI, "Menu playlist", "From the page", true));

        // Sidebar menu: fetches fresh metadata when the playlist page is not loaded.
        let ctx = egui::Context::default();
        let mut app = TonApp::test_app(&ctx);
        app.mixes.identify("synthetic-account");
        let (tx, rx) = std::sync::mpsc::channel();
        let (_evt_tx, evt_rx) = std::sync::mpsc::channel();
        app.bridge = Bridge { tx, rx: evt_rx };
        let card = Card { uri: URI.into(), kind: "playlist".into(), name: "Sidebar playlist".into(), own: true, editable: true, ..Default::default() };
        let mut now = 0.;
        let mut sidebar_frame = |app: &mut TonApp, events: Vec<Event>| -> Vec<(String, Pos2)> {
            now += 0.1;
            let out = ctx.run_ui(RawInput { time: Some(now), screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1120., 800.))), events, ..Default::default() }, |ui| app.sidebar_context_menu(ui, &card));
            let mut labels = Vec::new();
            for clipped in &out.shapes { collect_text_pos(&clipped.shape, &mut labels); }
            labels
        };
        sidebar_frame(&mut app, vec![]);
        let labels = sidebar_frame(&mut app, vec![]);
        let details_pos = labels.iter().find(|(t, _)| t == "Edit details").expect("Edit details in sidebar menu").1;
        sidebar_frame(&mut app, vec![Event::PointerMoved(details_pos)]);
        for pressed in [true, false] {
            sidebar_frame(&mut app, vec![Event::PointerButton { pos: details_pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }]);
        }
        sidebar_frame(&mut app, vec![]);
        assert_eq!(app.pending_edit_details.as_deref(), Some(URI));
        assert!(rx.try_iter().any(|c| matches!(c, Cmd::PlaylistRefresh(u) if u == URI)), "sidebar Edit details must request fresh metadata");
        let meta = Collection { source_account: "synthetic-account".into(), ctx: URI.into(), name: "Sidebar playlist".into(), desc: "From the sidebar".into(), own: true, editable: true, published: false, ..Default::default() };
        app.apply_playlist_refresh(URI, Ok(meta.clone()));
        let draft = app.edit_details.as_ref().expect("sidebar menu opens Edit details after metadata loads");
        assert_eq!((draft.uri.as_str(), draft.name.as_str(), draft.description.as_str(), draft.published), (URI, "Sidebar playlist", "From the sidebar", false));
        assert!(app.pending_edit_details.is_none());

        // A late sidebar response must not overwrite a draft the user already opened.
        app.edit_details = None;
        app.pending_edit_details = Some(URI.into());
        app.open_edit_details(URI, &meta);
        assert!(app.pending_edit_details.is_none(), "opening the dialog cancels the pending sidebar fetch");
        app.edit_details.as_mut().unwrap().name = "Kept draft".into();
        app.apply_playlist_refresh(URI, Ok(meta));
        assert_eq!(app.edit_details.as_ref().expect("draft stays open").name, "Kept draft");

        // The sidebar uses a loaded page directly without asking the bridge again.
        let (tx, rx) = std::sync::mpsc::channel();
        let (_evt_tx, evt_rx) = std::sync::mpsc::channel();
        app.bridge = Bridge { tx, rx: evt_rx };
        app.edit_details = None;
        app.pages.insert(URI.into(), PageData::Ready(Collection { own: true, editable: true, name: "Loaded page".into(), desc: "Cached".into(), published: true, ..Default::default() }));
        app.open_edit_details_from_card(URI, &card);
        let cached = app.edit_details.as_ref().expect("loaded page opens Edit details immediately");
        assert_eq!((cached.name.as_str(), cached.description.as_str()), ("Loaded page", "Cached"));
        assert!(!rx.try_iter().any(|c| matches!(c, Cmd::PlaylistRefresh(_))), "loaded page needs no refresh request");

        // A failed sidebar metadata load clears the pending state with a clear notice.
        app.edit_details = None;
        app.pending_edit_details = Some(URI.into());
        app.apply_playlist_refresh(URI, Err("Spotify did not allow this read".into()));
        assert!(app.pending_edit_details.is_none());
        assert!(app.notice.as_ref().is_some_and(|(m, _)| m.contains("Couldn't open playlist details")), "missing failure notice: {:?}", app.notice);
    }

    #[test]
    fn recommendations_request_samples_and_top_artists_once_per_track_list() {
        use crate::bridge::{Bridge, Cmd, Named};
        let ctx = egui::Context::default();
        let mut app = TonApp::test_app(&ctx);
        let (cmd_tx, cmd_rx) = std::sync::mpsc::channel();
        let (_evt_tx, evt_rx) = std::sync::mpsc::channel();
        app.bridge = Bridge { tx: cmd_tx, rx: evt_rx };
        let uri = "spotify:playlist:p";
        let mut page = Collection::default();
        page.ctx = uri.into();
        page.tracks = (0..10).map(|i| {
            let (artist, au) = match i % 5 {
                0 => ("Artist A", "spotify:artist:a"),
                1 => ("Artist B", "spotify:artist:b"),
                2 => ("Artist A", "spotify:artist:a"),
                3 => ("Artist C", "spotify:artist:c"),
                _ => ("Artist A", "spotify:artist:a"),
            };
            Track { uri: format!("spotify:track:{i}"), name: format!("Song {i}"), artists: vec![Named { name: artist.into(), uri: au.into() }], ms: 200_000.0, ..Default::default() }
        }).collect();
        app.pages.insert(uri.into(), PageData::Ready(page));
        app.request_recommendations(uri);
        let sent: Vec<_> = cmd_rx.try_iter().collect();
        let Some(Cmd::Recommendations { uri: got, samples, artists }) = sent.first() else { panic!("no request sent: {sent:?}"); };
        assert_eq!(got, uri);
        assert_eq!(samples, &vec!["spotify:track:0".to_string(), "spotify:track:3".to_string(), "spotify:track:6".to_string(), "spotify:track:9".to_string()]);
        assert_eq!(artists.len(), 3, "top three artists: {artists:?}");
        assert_eq!(artists[0], "spotify:artist:a");
        assert!(matches!(app.recs.get(uri).map(|e| &e.state), Some(RecState::Loading)));

        // Same track list: the cached request is not sent again.
        app.request_recommendations(uri);
        assert!(cmd_rx.try_iter().next().is_none(), "unchanged playlist requested again");

        // Add one song: fingerprint changes and a fresh request goes out.
        if let Some(PageData::Ready(c)) = app.pages.get_mut(uri) {
            c.tracks.push(Track { uri: "spotify:track:new".into(), name: "New".into(), ..Default::default() });
        }
        app.request_recommendations(uri);
        assert!(cmd_rx.try_iter().any(|c| matches!(c, Cmd::Recommendations { uri: u, .. } if u == uri)), "changed playlist did not request new suggestions");
    }

    #[test]
    fn recommendation_event_replaces_loading_with_ranked_suggestions() {
        use crate::bridge::{Named, Bridge};
        use crate::recommend::{RecCandidate, RecPayload};
        let ctx = egui::Context::default();
        let mut app = TonApp::test_app(&ctx);
        let (cmd_tx, _cmd_rx) = std::sync::mpsc::channel();
        let (_evt_tx, evt_rx) = std::sync::mpsc::channel();
        app.bridge = Bridge { tx: cmd_tx, rx: evt_rx };
        let uri = "spotify:playlist:p";
        let mut page = Collection::default();
        page.ctx = uri.into();
        page.tracks = vec![Track { uri: "spotify:track:pressure".into(), name: "Pressure".into(), artists: vec![Named { name: "MIESS".into(), uri: "spotify:artist:miess".into() }], ms: 200_000.0, ..Default::default() }];
        let fp = crate::recommend::playlist_fingerprint(&page.tracks);
        app.pages.insert(uri.into(), PageData::Ready(page));
        app.recs.insert(uri.into(), RecCacheEntry { fingerprint: fp, state: RecState::Loading });
        let payload = RecPayload {
            source: "spotify".into(),
            candidates: vec![RecCandidate {
                track: Track { uri: "spotify:track:next".into(), name: "Night Signal".into(), artists: vec![Named { name: "MIESS".into(), uri: "spotify:artist:miess".into() }], ms: 205_000.0, ..Default::default() },
                source: "spotify".into(),
                audio: None,
            }],
            seed_audio: vec![],
            seed_total: 4,
        };
        app.apply_recommendations(uri, Ok(payload));
        match app.recs.get(uri).map(|e| &e.state) {
            Some(RecState::Ready(set)) => {
                assert_eq!(set.items.len(), 1);
                assert!(set.basis.contains("Spotify's playlist suggestions"));
                assert!(set.items[0].reasons.iter().any(|r| r.contains("More from MIESS")));
            }
            _ => panic!("recommendations were not applied"),
        }
        app.apply_recommendations(uri, Err("offline".into()));
        assert!(matches!(app.recs.get(uri).map(|e| &e.state), Some(RecState::Failed(e)) if e == "offline"));
    }

    fn sort_sample() -> Vec<Track> {
        let named = |name: &str| crate::bridge::Named { name: name.into(), uri: String::new() };
        vec![
            Track { uri: "spotify:track:z".into(), name: "Zebra".into(), artists: vec![named("Beta")], album: named("B Album"), added: "2024-01-02".into(), ms: 300_000.0, ..Default::default() },
            Track { uri: "spotify:track:a".into(), name: "alpha".into(), artists: vec![named("Alpha")], album: named("A Album"), added: String::new(), ms: 100_000.0, ..Default::default() },
            Track { uri: "spotify:track:m".into(), name: "Mid".into(), artists: vec![named("Gamma")], album: named("C Album"), added: "2024-01-01".into(), ms: 200_000.0, ..Default::default() },
            Track { uri: "spotify:track:b".into(), name: "beta".into(), artists: vec![named("Delta")], album: named("A Album"), added: "2024-01-03".into(), ms: 100_000.0, ..Default::default() },
        ]
    }

    fn names(tracks: &[Track]) -> Vec<&str> {
        tracks.iter().map(|t| t.name.as_str()).collect()
    }

    #[test]
    fn collection_sorting_covers_every_key_direction_and_stable_ties() {
        let tracks = sort_sample();
        assert_eq!(names(&sort_collection_tracks(&tracks, "", false)), ["Zebra", "alpha", "Mid", "beta"]);
        assert_eq!(names(&sort_collection_tracks(&tracks, "unknown", true)), ["Zebra", "alpha", "Mid", "beta"]);
        assert_eq!(names(&sort_collection_tracks(&tracks, "title", false)), ["alpha", "beta", "Mid", "Zebra"]);
        assert_eq!(names(&sort_collection_tracks(&tracks, "title", true)), ["Zebra", "Mid", "beta", "alpha"]);
        assert_eq!(names(&sort_collection_tracks(&tracks, "artist", false)), ["alpha", "Zebra", "beta", "Mid"]);
        assert_eq!(names(&sort_collection_tracks(&tracks, "artist", true)), ["Mid", "beta", "Zebra", "alpha"]);
        assert_eq!(names(&sort_collection_tracks(&tracks, "album", false)), ["alpha", "beta", "Zebra", "Mid"]);
        assert_eq!(names(&sort_collection_tracks(&tracks, "album", true)), ["Mid", "Zebra", "alpha", "beta"]);
        assert_eq!(names(&sort_collection_tracks(&tracks, "added", false)), ["Mid", "Zebra", "beta", "alpha"]);
        assert_eq!(names(&sort_collection_tracks(&tracks, "added", true)), ["beta", "Zebra", "Mid", "alpha"]);
        assert_eq!(names(&sort_collection_tracks(&tracks, "duration", false)), ["alpha", "beta", "Mid", "Zebra"]);
        assert_eq!(names(&sort_collection_tracks(&tracks, "duration", true)), ["Zebra", "Mid", "alpha", "beta"]);
        assert_eq!(collection_sort_label("title"), "Title");
        assert_eq!(collection_sort_key("nonsense"), "");
    }

    #[test]
    fn album_and_artist_links_and_embeds_are_well_formed() {
        assert_eq!(page_link("spotify:album:abc123", "album").as_deref(), Some("https://open.spotify.com/album/abc123"));
        assert_eq!(page_link("spotify:artist:xyz", "artist").as_deref(), Some("https://open.spotify.com/artist/xyz"));
        let embed = page_embed("spotify:album:abc123", "album").expect("album embed");
        assert!(embed.contains("https://open.spotify.com/embed/album/abc123"), "{embed}");
        let artist_embed = page_embed("spotify:artist:xyz", "artist").expect("artist embed");
        assert!(artist_embed.contains("https://open.spotify.com/embed/artist/xyz"), "{artist_embed}");
        assert!(page_link("spotify:playlist:abc", "album").is_none());
        assert!(page_link("spotify:album:", "album").is_none());
        assert!(page_link("spotify:artist:xyz", "playlist").is_none());
        assert!(page_embed("spotify:playlist:abc", "album").is_none());
    }
}
