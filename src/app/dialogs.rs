use super::*;

impl TonApp {
    /// Spotify's "already added" question: add the songs anyway, only the new ones, or none.
    pub(super) fn dup_dialog(&mut self, ctx: &egui::Context) {
        let Some((playlist, uris, dups)) = self.dup_prompt.clone() else { return };
        let name = self.playlist_name(&playlist);
        let all = dups.len() >= uris.len();
        let fresh: Vec<String> = uris.iter().filter(|u| !dups.contains(u)).cloned().collect();
        let mut choice: Option<Vec<String>> = None;
        let mut close = false;
        let text = self.c("text");
        let sub = self.c("subtext");
        let card = self.c("main-elevated");
        let accent = self.c("button");
        let modal = egui::Modal::new(egui::Id::unique("tonebox-dup"))
            .frame(Frame::new().fill(card).corner_radius(self.card_radius()).inner_margin(Margin::same(24)))
            .show(ctx, |ui| {
                ui.set_width(380.0);
                ui.label(egui::RichText::new(if all { "Already added" } else { "Some already added" }).font(bold(20.0)).color(text));
                ui.add_space(8.0);
                let line = if all {
                    if uris.len() == 1 { format!("This song is already in your playlist \"{name}\".") } else { format!("These songs are already in your playlist \"{name}\".") }
                } else {
                    format!("{} of these {} songs are already in your playlist \"{name}\".", dups.len(), uris.len())
                };
                ui.label(egui::RichText::new(line).font(regular(14.0)).color(sub));
                ui.add_space(20.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    let main = egui::Button::new(egui::RichText::new(if all { "Add anyway" } else { "Add all" }).font(bold(14.0)).color(on(accent))).fill(accent).corner_radius(16).min_size(vec2(0.0, 32.0));
                    if ui.add(main).clicked() {
                        choice = Some(uris.clone());
                    }
                    let second = if all { "Don't add" } else { "Add new ones" };
                    if ui.add(egui::Button::new(egui::RichText::new(second).font(bold(14.0)).color(text)).frame(false).min_size(vec2(0.0, 32.0))).clicked() {
                        if all { close = true } else { choice = Some(fresh.clone()) }
                    }
                });
            });
        if let Some(list) = choice {
            self.add_songs(&playlist, &name, list, false);
            close = true;
        }
        if close || modal.should_close() {
            self.dup_prompt = None;
        }
    }

    pub(super) fn update_dialog(&mut self, ctx: &egui::Context) {
        if !self.update_dialog_open {
            return;
        }
        let Some(rel) = self.update_available.clone() else {
            self.update_dialog_open = false;
            return;
        };
        let dl = self.update_download.as_ref().and_then(|s| s.lock().ok().map(|g| g.clone()));
        let installing = self.update_installing.is_some();
        let text = self.c("text");
        let sub = self.c("subtext");
        let card = self.c("main-elevated");
        let accent = self.c("button");
        let error_col = self.c("notification-error");
        let update_error = self.update_error.clone();
        let mut close = false;
        let mut start_dl = false;
        let mut skip_ver = false;
        let mut cancel_dl = false;
        let modal = egui::Modal::new(egui::Id::unique("tonebox-update"))
            .frame(Frame::new().fill(card).corner_radius(self.card_radius()).inner_margin(Margin::same(24)))
            .show(ctx, |ui| {
                ui.set_width(440.0);
                ui.label(egui::RichText::new(&rel.title).font(bold(20.0)).color(text));
                ui.add_space(4.0);
                let meta = if rel.published_at.is_empty() {
                    format!("Installed v{}  ·  newest v{}", updater::CURRENT_VERSION, rel.version)
                } else {
                    format!("Installed v{}  ·  newest v{}  ·  {}", updater::CURRENT_VERSION, rel.version, rel.published_at)
                };
                ui.label(egui::RichText::new(meta).font(regular(13.0)).color(sub));
                ui.add_space(12.0);
                if !rel.changelog.is_empty() {
                    egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                        ui.add(egui::Label::new(egui::RichText::new(&rel.changelog).font(regular(13.0)).color(text)).wrap());
                    });
                    ui.add_space(12.0);
                } else {
                    ui.add(egui::Label::new(egui::RichText::new("The notes for this release are on the GitHub page.").font(regular(13.0)).color(sub)).wrap());
                    ui.add_space(12.0);
                }
                if installing {
                    ui.label(egui::RichText::new("Updating Tonebox…").font(regular(14.0)).color(text));
                    ui.add_space(8.0);
                    ui.spinner();
                    ui.add_space(8.0);
                    ui.add(egui::Label::new(egui::RichText::new("Tonebox closes and restarts by itself. You don't need to do anything.").font(regular(13.0)).color(sub)).wrap());
                } else if let Some(ref d) = dl {
                    ui.label(egui::RichText::new(&d.phase).font(regular(13.0)).color(text));
                    ui.add_space(6.0);
                    ui.add(egui::ProgressBar::new(d.frac()).show_percentage());
                    ui.add_space(14.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if d.running && ui.button("Cancel").clicked() {
                            cancel_dl = true;
                        }
                    });
                } else {
                    ui.add(egui::Label::new(egui::RichText::new("Downloads Tonebox Setup from GitHub, verifies its SHA-256 checksum, and runs the installer.").font(regular(12.0)).color(sub)).wrap());
                    if let Some(err) = update_error {
                        ui.add_space(8.0);
                        ui.add(egui::Label::new(egui::RichText::new(err).font(regular(13.0)).color(error_col)).wrap());
                    }
                    ui.add_space(16.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        #[cfg(target_os = "windows")]
                        {
                            let can_dl = rel.installer_url.is_some();
                            let main = egui::Button::new(egui::RichText::new("Download & Run Setup").font(bold(14.0)).color(on(accent))).fill(accent).corner_radius(16).min_size(vec2(0.0, 32.0));
                            if ui.add_enabled(can_dl, main).clicked() {
                                start_dl = true;
                            }
                        }
                        if ui.button("Later").clicked() {
                            close = true;
                        }
                        if ui.button("Skip version").clicked() {
                            skip_ver = true;
                        }
                        if ui.button("GitHub").clicked() {
                            updater::open_url(&rel.html_url);
                        }
                    });
                }
            });
        if !installing && modal.should_close() && dl.as_ref().is_none_or(|d| !d.running) {
            close = true;
        }
        if cancel_dl {
            if let Some(slot) = &self.update_download {
                if let Ok(mut g) = slot.lock() {
                    g.cancelled = true;
                }
            }
        }
        if start_dl {
            self.update_setup_launched = false;
            self.update_error = None;
            self.update_download = Some(updater::spawn_download_and_verify(ctx.clone(), rel.clone()));
        }
        if skip_ver {
            self.settings.skipped_version = rel.version;
            self.save_settings();
            self.update_dialog_open = false;
        } else if close {
            self.update_dialog_open = false;
        }
    }

    /// Spotify-style Edit details dialog for an own editable playlist, opened by clicking its cover.
    pub(super) fn edit_details_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut draft) = self.edit_details.take() else { return };
        let text = self.c("text");
        let sub = self.c("subtext");
        let card = self.c("main-elevated");
        let accent = self.c("button");
        let highlight = self.c("highlight");
        let (img, custom_img) = match self.pages.get(&draft.uri) {
            Some(PageData::Ready(c)) => (c.img.clone(), c.custom_img),
            _ => (draft.img.clone(), draft.custom_img),
        };
        let mut save = false;
        let mut cancel = ctx.input(|i| i.key_pressed(Key::Escape));
        let mut change_photo = false;
        let mut remove_photo = false;
        let modal = egui::Modal::new(egui::Id::unique("tonebox-edit-details"))
            .frame(Frame::new().fill(card).corner_radius(self.card_radius()).inner_margin(Margin::same(24)))
            .show(ctx, |ui| {
                ui.set_width(640.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Edit details").font(bold(20.0)).color(text));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icon_button(ui, Icon::Close, 28.0, 0.5, sub, text, true).on_hover_text("Close").clicked() {
                            cancel = true;
                        }
                    });
                });
                ui.add_space(12.0);
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(190.0);
                        let (rect, _) = ui.allocate_exact_size(Vec2::splat(190.0), Sense::hover());
                        self.cov(ui.painter(), rect, &img, 6.0, false);
                        ui.add_space(8.0);
                        let w = ui.available_width();
                        let change = egui::Button::new(egui::RichText::new("Change photo").font(bold(13.0)).color(text))
                            .fill(highlight).corner_radius(16).min_size(vec2(w, 32.0));
                        if ui.add(change).clicked() { change_photo = true; }
                        if custom_img {
                            let remove = egui::Button::new(egui::RichText::new("Remove photo").font(bold(13.0)).color(text))
                                .fill(highlight).corner_radius(16).min_size(vec2(w, 32.0));
                            if ui.add(remove).clicked() { remove_photo = true; }
                        }
                    });
                    ui.add_space(16.0);
                    ui.vertical(|ui| {
                        let field_w = ui.available_width();
                        ui.label(egui::RichText::new("Name").font(bold(13.0)).color(sub));
                        ui.add(egui::TextEdit::singleline(&mut draft.name).hint_text("Playlist name")
                            .font(regular(15.0)).desired_width(field_w));
                        ui.add_space(10.0);
                        ui.label(egui::RichText::new("Description").font(bold(13.0)).color(sub));
                        ui.add(egui::TextEdit::multiline(&mut draft.description).hint_text("Add an optional description")
                            .font(regular(15.0)).desired_rows(4).desired_width(field_w));
                        ui.add_space(10.0);
                        ui.label(egui::RichText::new(format!("Visibility: {}", if draft.published { "Public" } else { "Private" }))
                            .font(regular(13.0)).color(sub));
                        let vis_label = if draft.published { "Make private" } else { "Make public" };
                        let vis = egui::Button::new(egui::RichText::new(vis_label).font(bold(13.0)).color(text))
                            .fill(highlight).corner_radius(16).min_size(vec2(0.0, 32.0));
                        if ui.add(vis).clicked() { draft.published = !draft.published; }
                    });
                });
                ui.add_space(14.0);
                ui.add(egui::Label::new(egui::RichText::new("By uploading a photo, you confirm that you have the right to use it and that it follows Spotify's Terms of Service and Content Policy.").font(regular(12.0)).color(sub)).wrap());
                ui.add_space(16.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    let main = egui::Button::new(egui::RichText::new("Save").font(bold(14.0)).color(on(accent)))
                        .fill(accent).corner_radius(16).min_size(vec2(0.0, 32.0));
                    if ui.add_enabled(!draft.name.trim().is_empty(), main).clicked() { save = true; }
                    if ui.add(egui::Button::new(egui::RichText::new("Cancel").font(bold(14.0)).color(text)).frame(false).min_size(vec2(0.0, 32.0))).clicked() {
                        cancel = true;
                    }
                });
            });
        if save {
            if let Some((op, arg, done)) = edit_details_edit(&draft) {
                self.edit(op, arg, done, &[]);
            }
        } else if cancel || modal.should_close() {
            // Closing or cancelling keeps the playlist unchanged.
        } else {
            let uri = draft.uri.clone();
            self.edit_details = Some(draft);
            if change_photo { self.change_playlist_image(&uri); }
            if remove_photo { self.remove_playlist_image(&uri); }
        }
    }

    /// The playlist dialogs (new, rename, delete), drawn over the window.
    pub(super) fn playlist_dialog(&mut self, ctx: &egui::Context) {
        let text = self.c("text");
        let sub = self.c("subtext");
        let card = self.c("main-elevated");
        let accent = self.c("button");
        let danger = self.c("notification-error");

        if let Some((draft, uris)) = self.new_playlist.take() {
            let mut typed = draft;
            let mut save = false;
            let mut cancel = ctx.input(|i| i.key_pressed(Key::Escape));
            let modal = egui::Modal::new(egui::Id::unique("tonebox-new-playlist"))
                .frame(Frame::new().fill(card).corner_radius(self.card_radius()).inner_margin(Margin::same(24)))
                .show(ctx, |ui| {
                    ui.set_width(400.0);
                    ui.label(egui::RichText::new("New playlist").font(bold(20.0)).color(text));
                    ui.add_space(8.0);
                    let line = if uris.is_empty() {
                        "Give the playlist a name.".to_string()
                    } else if uris.len() == 1 {
                        "Name the playlist for this song.".to_string()
                    } else {
                        format!("Name the playlist for these {} songs.", uris.len())
                    };
                    ui.label(egui::RichText::new(line).font(regular(13.0)).color(sub));
                    ui.add_space(12.0);
                    let r = ui.add(egui::TextEdit::singleline(&mut typed).hint_text("Playlist name").font(regular(15.0)).desired_width(ui.available_width()));
                    if !r.has_focus() {
                        r.request_focus();
                    }
                    if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        save = true;
                    }
                    ui.add_space(20.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        let main = egui::Button::new(egui::RichText::new("Create").font(bold(14.0)).color(on(accent))).fill(accent).corner_radius(16).min_size(vec2(0.0, 32.0));
                        if ui.add_enabled(new_playlist_name(&typed).is_some(), main).clicked() {
                            save = true;
                        }
                        if ui.add(egui::Button::new(egui::RichText::new("Cancel").font(bold(14.0)).color(text)).frame(false).min_size(vec2(0.0, 32.0))).clicked() {
                            cancel = true;
                        }
                    });
                });
            if save {
                if let Some((op, arg, done)) = new_playlist_edit(&typed, &uris) {
                    self.edit(op, arg, done, &[]);
                } else {
                    self.new_playlist = Some((typed, uris));
                }
            } else if !cancel && !modal.should_close() {
                // Still typing: keep the draft for the next frame.
                self.new_playlist = Some((typed, uris));
            }
        }

        if let Some((uri, draft)) = self.rename_playlist.take() {
            let mut typed = draft;
            let mut save = false;
            let mut cancel = ctx.input(|i| i.key_pressed(Key::Escape));
            let modal = egui::Modal::new(egui::Id::unique("tonebox-rename"))
                .frame(Frame::new().fill(card).corner_radius(self.card_radius()).inner_margin(Margin::same(24)))
                .show(ctx, |ui| {
                    ui.set_width(380.0);
                    ui.label(egui::RichText::new("Rename playlist").font(bold(20.0)).color(text));
                    ui.add_space(12.0);
                    let r = ui.add(egui::TextEdit::singleline(&mut typed).font(regular(15.0)).desired_width(ui.available_width()));
                    if !r.has_focus() {
                        r.request_focus();
                    }
                    if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        save = true;
                    }
                    ui.add_space(20.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        let main = egui::Button::new(egui::RichText::new("Save").font(bold(14.0)).color(on(accent))).fill(accent).corner_radius(16).min_size(vec2(0.0, 32.0));
                        if ui.add_enabled(!typed.trim().is_empty(), main).clicked() {
                            save = true;
                        }
                        if ui.add(egui::Button::new(egui::RichText::new("Cancel").font(bold(14.0)).color(text)).frame(false).min_size(vec2(0.0, 32.0))).clicked() {
                            cancel = true;
                        }
                    });
                });
            if save {
                let name = typed.trim().to_string();
                if !name.is_empty() {
                    let done = format!("Renamed to {name}");
                    let reload = uri.clone();
                    self.edit("renamePlaylist", json!({"uri": uri, "name": name}), done, &[reload.as_str()]);
                } else {
                    self.rename_playlist = Some((uri, typed));
                }
            } else if !cancel && !modal.should_close() {
                // Still typing: keep the draft for the next frame.
                self.rename_playlist = Some((uri, typed));
            }
        }

        if let Some((uri, name)) = self.delete_playlist.take() {
            let mut delete = false;
            let mut cancel = ctx.input(|i| i.key_pressed(Key::Escape));
            let modal = egui::Modal::new(egui::Id::unique("tonebox-delete-playlist"))
                .frame(Frame::new().fill(card).corner_radius(self.card_radius()).inner_margin(Margin::same(24)))
                .show(ctx, |ui| {
                    ui.set_width(400.0);
                    ui.label(egui::RichText::new("Delete playlist?").font(bold(20.0)).color(text));
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new(format!("\"{name}\" will be removed from your account. This can't be undone.")).font(regular(14.0)).color(sub));
                    ui.add_space(20.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        let main = egui::Button::new(egui::RichText::new("Delete").font(bold(14.0)).color(on(danger))).fill(danger).corner_radius(16).min_size(vec2(0.0, 32.0));
                        if ui.add(main).clicked() {
                            delete = true;
                        }
                        if ui.add(egui::Button::new(egui::RichText::new("Cancel").font(bold(14.0)).color(text)).frame(false).min_size(vec2(0.0, 32.0))).clicked() {
                            cancel = true;
                        }
                    });
                });
            if delete {
                let done = format!("Deleted {name}");
                if self.route == Route::Open(uri.clone()) {
                    self.go(Route::Home);
                }
                self.edit("deletePlaylist", json!(uri), done, &[]);
            } else if !cancel && !modal.should_close() {
                self.delete_playlist = Some((uri, name));
            }
        }
    }

}

/// The trimmed name for a new playlist, or None while the name is empty.
/// Build one edit command for the fields that differ from the values the dialog opened with.
fn edit_details_edit(draft: &EditDetailsDraft) -> Option<(&'static str, serde_json::Value, String)> {
    let name = draft.name.trim();
    if name.is_empty() { return None; }
    let description = draft.description.trim();
    let mut arg = json!({"uri": draft.uri});
    let mut changed = false;
    if name != draft.original_name.trim() {
        arg["name"] = json!(name);
        changed = true;
    }
    if description != draft.original_description.trim() {
        arg["description"] = json!(description);
        changed = true;
    }
    if draft.published != draft.original_published {
        arg["published"] = json!(draft.published);
        changed = true;
    }
    changed.then(|| ("editPlaylistDetails", arg, "Playlist details updated".to_string()))
}

fn new_playlist_name(draft: &str) -> Option<String> {
    let name = draft.trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// The edit command for a named new playlist, with any songs to add after it is made.
fn new_playlist_edit(draft: &str, uris: &[String]) -> Option<(&'static str, serde_json::Value, String)> {
    let name = new_playlist_name(draft)?;
    Some(("newPlaylist", json!({"name": name, "uris": uris}), format!("Created playlist {name}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_playlist_needs_a_trimmed_nonempty_name() {
        assert_eq!(new_playlist_name(""), None);
        assert_eq!(new_playlist_name("   "), None);
        assert_eq!(new_playlist_name("  Road trip  "), Some("Road trip".into()));
        assert!(new_playlist_edit("  ", &[]).is_none());
    }

    fn details_draft() -> EditDetailsDraft {
        EditDetailsDraft {
            uri: "spotify:playlist:mine".into(), name: "Old name".into(), description: "Old desc".into(), published: true,
            original_name: "Old name".into(), original_description: "Old desc".into(), original_published: true,
            img: String::new(), custom_img: false,
        }
    }

    #[test]
    fn edit_details_only_sends_changed_fields_and_refuses_empty_names() {
        let mut draft = details_draft();
        assert!(edit_details_edit(&draft).is_none());
        draft.name = "  New name  ".into();
        draft.description = "New desc".into();
        draft.published = false;
        let (op, arg, done) = edit_details_edit(&draft).expect("changes");
        assert_eq!(op, "editPlaylistDetails");
        assert_eq!(arg, json!({"uri": "spotify:playlist:mine", "name": "New name", "description": "New desc", "published": false}));
        assert_eq!(done, "Playlist details updated");
        draft.name = "   ".into();
        assert!(edit_details_edit(&draft).is_none());
        let mut only_visibility = details_draft();
        only_visibility.published = false;
        let (_, arg, _) = edit_details_edit(&only_visibility).expect("visibility change");
        assert_eq!(arg, json!({"uri": "spotify:playlist:mine", "published": false}));
    }

    #[test]
    fn creating_a_playlist_carries_its_name_and_songs() {
        let uris = vec!["spotify:track:a".to_string(), "spotify:track:b".to_string()];
        let (op, arg, done) = new_playlist_edit("  Pressure mix ", &uris).expect("valid name");
        assert_eq!(op, "newPlaylist");
        assert_eq!(arg, json!({"name": "Pressure mix", "uris": ["spotify:track:a", "spotify:track:b"]}));
        assert_eq!(done, "Created playlist Pressure mix");
        let (_, empty, _) = new_playlist_edit("Empty list", &[]).expect("valid name");
        assert_eq!(empty, json!({"name": "Empty list", "uris": []}));
    }
}
