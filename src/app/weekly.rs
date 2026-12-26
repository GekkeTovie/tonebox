//! Native Discover Weekly view. Only the source link persists; track metadata is transient.
use super::*;

/// At most one bounded list of provider-returned metadata in memory, never serialized.
/// A request gets a process-wide unique ticket so logout/relink A → B → A cannot revive a late A.
#[derive(Default)]
pub(in crate::app) enum WeeklyView {
    #[default]
    Empty,
    Loading(u64),
    Ready(Collection, Instant),
    Unavailable(String, Instant),
}
impl WeeklyView {
    pub(super) const TTL: Duration = Duration::from_secs(15 * 60);
    pub(super) fn begin(&mut self, now: Instant, force: bool) -> Option<u64> {
        self.expire(now);
        let ok = match &*self {
            Self::Empty => true,
            Self::Ready(_, at) => {
                force && now.saturating_duration_since(*at) >= Duration::from_secs(30)
            }
            Self::Unavailable(_, until) => force && now >= *until,
            Self::Loading(_) => false,
        };
        if !ok {
            return None;
        }
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        *self = Self::Loading(id);
        Some(id)
    }
    pub(in crate::app) fn expire(&mut self, now: Instant) {
        if matches!(self, Self::Ready(_,at) if now.saturating_duration_since(*at)>=Self::TTL) {
            *self = Self::Empty;
        }
    }
    pub(in crate::app) fn accept(
        &mut self,
        id: u64,
        account: &str,
        uri: &str,
        r: Result<Collection, String>,
        now: Instant,
    ) {
        if !matches!(self, Self::Loading(active) if *active==id) {
            return;
        }
        *self = match r {
            Ok(c)
                if !account.is_empty()
                    && c.source_account == account
                    && c.ctx == uri
                    && c.items_status.is_empty()
                    && c.tracks.len() <= 100 =>
            {
                Self::Ready(c, now)
            }
            Ok(c) if !account.is_empty() && c.source_account == account && c.ctx == uri => {
                let status = match c.items_status.as_str() {
                    "unavailable" => "unavailable",
                    "limited" => "limited",
                    _ => "failed",
                };
                Self::Unavailable(
                    status.into(),
                    now + Duration::from_secs(u64::from(c.retry_seconds.max(60))),
                )
            }
            _ => Self::Unavailable("failed".into(), now + Duration::from_secs(60)),
        }
    }
}

impl TonApp {
    fn bind_weekly(&mut self, raw: Option<&str>) -> bool {
        if !self.settings.mix_pins.set_weekly(&self.mixes.account, raw) {
            return false;
        }
        self.mixes.weekly = WeeklyView::Empty;
        self.mixes.weekly_input.clear();
        self.mixes.weekly_setup = false;
        #[cfg(test)]
        if self.offline_fixture {
            return true;
        }
        self.save_settings();
        true
    }
    /// Candidate rows are from the signed-in client's library and carry provider identity /
    /// personalization evidence. Names only affect sort order; they never bind a playlist.
    pub(super) fn weekly_candidates(&self) -> Vec<(String, String)> {
        let mut seen = std::collections::HashSet::new();
        let mut options: Vec<_> = self
            .library
            .iter()
            .chain(&self.mixes.extra)
            .chain(self.mixes.history.iter().filter(|c| {
                !self
                    .settings
                    .mix_pins
                    .history_hidden(&self.mixes.account, &c.uri)
            }))
            .filter(|c| {
                c.kind == "playlist"
                    && !c.name.trim().is_empty()
                    && (self.mixes.protected.contains(&c.uri)
                        || self.mixes.history_protected.contains(&c.uri)
                        || c.name.eq_ignore_ascii_case("Discover Weekly"))
                    && playlist_uri(&c.uri).as_deref() == Some(c.uri.as_str())
                    && seen.insert(c.uri.as_str())
            })
            .map(|c| (c.uri.clone(), c.name.clone()))
            .collect();
        options.sort_by_key(|(_, name)| {
            (
                !name.eq_ignore_ascii_case("Discover Weekly"),
                name.to_lowercase(),
            )
        });
        options
    }
    fn request_weekly(&mut self, uri: &str, force: bool) {
        if self.conn != Conn::Connected
            || self.mixes.account.is_empty()
            || self.settings.mix_pins.weekly_uri(&self.mixes.account) != Some(uri)
        {
            return;
        }
        if let Some(ticket) = self.mixes.weekly.begin(Instant::now(), force) {
            self.bridge.send(Cmd::Weekly {
                account: self.mixes.account.clone(),
                uri: uri.into(),
                ticket,
            });
        }
    }
    pub(in crate::app) fn weekly_page(&mut self, ui: &mut Ui) {
        let account = self.mixes.account.clone();
        let source = self
            .settings
            .mix_pins
            .weekly_uri(&account)
            .map(str::to_owned);
        ui.add_space(12.);
        ui.heading("Discover Weekly");
        if account.is_empty() || self.conn != Conn::Connected {
            ui.label("Connect your Spotify desktop account to see its weekly mix.");
            ui.hyperlink_to("Open Discover Weekly in Spotify", DISCOVER);
            return;
        }
        if self.mixes.weekly_setup || source.is_none() {
            ui.label("Saved and recently played playlists already open directly from Your Library. Choose your own weekly source here only if you want to identify that exact mix.");
            ui.label("Only the link is saved on this device for this account.");
            ui.add_space(8.);
            let options = self.weekly_candidates();
            if !options.is_empty() {
                ui.label("From your Spotify library");
                egui::ScrollArea::vertical()
                    .id_salt("weekly-candidates")
                    .max_height(136.)
                    .show(ui, |ui| {
                        for (uri, name) in options {
                            ui.horizontal_wrapped(|ui| {
                                if ui
                                    .link(&name)
                                    .on_hover_text(format!("Use this exact playlist: {uri}"))
                                    .clicked()
                                {
                                    self.bind_weekly(Some(&uri));
                                }
                                ui.small(format!("…{}", &uri[uri.len() - 6..]));
                            });
                        }
                    });
            }
            if let Some(next) = self.mixes.next
                && !self.mixes.pending
                && self.mixes.retry.is_none_or(|t| Instant::now() >= t)
                && ui.link("Load more saved playlists").clicked()
            {
                self.mixes.pending = true;
                self.bridge.send(Cmd::MixPage(next, account));
            }
            ui.add_space(8.);
            ui.hyperlink_to("Find my Discover Weekly on Spotify", DISCOVER);
            ui.label("In Spotify, use Share → Copy playlist link, then paste it here.");
            ui.add(
                egui::TextEdit::singleline(&mut self.mixes.weekly_input)
                    .char_limit(2048)
                    .hint_text("Your Spotify playlist link or URI"),
            );
            let parsed = playlist_uri(&self.mixes.weekly_input);
            if ui
                .add_enabled(parsed.is_some(), egui::Button::new("Link this playlist"))
                .clicked()
            {
                self.bind_weekly(parsed.as_deref());
            }
            if source.is_some() {
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Keep current source").clicked() {
                        self.mixes.weekly_input.clear();
                        self.mixes.weekly_setup = false;
                    }
                    if ui.button("Unlink on this device").clicked() {
                        self.bind_weekly(None);
                    }
                });
            }
            return;
        }
        let uri = source.unwrap();
        self.request_weekly(&uri, false);
        let list_name = match &self.mixes.weekly {
            WeeklyView::Ready(c, _) if !c.name.is_empty() => c.name.clone(),
            _ => self.library.iter().chain(&self.mixes.extra).find(|c| c.uri == uri)
                .map(|c| c.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| "Your linked playlist".into()),
        };
        ui.horizontal_wrapped(|ui| {
            if ui.link("Change source").clicked() {
                self.mixes.weekly_setup = true;
            }
            self.playlist_more(ui, &uri, &list_name, None, false);
            let now = Instant::now();
            let can_refresh = match &self.mixes.weekly {
                WeeklyView::Ready(_, at) => {
                    now.saturating_duration_since(*at) >= Duration::from_secs(30)
                }
                WeeklyView::Unavailable(_, until) => now >= *until,
                _ => false,
            };
            if ui
                .add_enabled(can_refresh, egui::Button::new("Refresh"))
                .clicked()
            {
                self.request_weekly(&uri, true);
            }
        });
        match &self.mixes.weekly {
            WeeklyView::Ready(c, at) => {
                ui.ctx()
                    .request_repaint_after(WeeklyView::TTL.saturating_sub(at.elapsed()));
                let title = ui.add(egui::Label::new(format!("{list_name} · Spotify")).sense(Sense::click()));
                // Disentangle the immutable snapshot from popup actions on the application.
                let truncated = c.truncated;
                let partial = c.partial;
                let tracks = c.tracks.clone();
                title.context_menu(|ui| self.playlist_header_menu(ui, &uri, &list_name, None, false));
                if truncated {
                    ui.label("Showing up to the first 100 items returned by Spotify.");
                }
                if partial {
                    ui.label("Spotify returned only part of this track list.");
                }
                if tracks.is_empty() {
                    ui.label("This playlist is empty.");
                    return;
                }
                egui::ScrollArea::vertical()
                    .id_salt("weekly-tracks")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        // Reuse ordinary Spotify-context rows. No fabricated context, queue, playlist
                        // write, new media path or attempt to change the account's playback rules.
                        self.track_table(ui, 8., &tracks, &uri, true, false, true);
                    });
            }
            WeeklyView::Unavailable(status, _) => {
                ui.label(match status.as_str(){
                    "unavailable"=>"Spotify has not shared this playlist’s tracks with ToneBox for this account.",
                    "limited"=>"Spotify has asked ToneBox to wait before refreshing.",
                    _=>"ToneBox couldn’t read this playlist right now.",
                });
                spotify_link(ui, &uri);
            }
            _ => {
                ui.spinner();
                ui.label("Reading your weekly mix from Spotify…");
            }
        }
    }
}
