//! Theme-aware in-app UI for Tonebox's built-in 1-click GitHub Log Reporter.

use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use eframe::egui::{
    self, Align, Color32, CornerRadius, Frame, Layout, Margin, RichText, ScrollArea, Sense, Stroke,
    TextEdit, Ui, vec2,
};

use crate::log_report::{
    AuthStatus, BuiltIssue, DiagnosticsBundle, IssueCategory, RELAY_WORKER_TEMPLATE, ReportDraft,
    ReporterConfig, SectionStatus, Severity, SubmitMode, SubmitOutcome, build_issue,
    collect_diagnostics, detect_gh_auth, history_from_outcome, load_config, open_logs_folder,
    open_url, redact_text, resolve_mode, save_config, submit_issue,
};
use crate::logger;
use crate::spicetify::Palette;
use crate::ui_kit::{bold, mono, on, regular, with_alpha};

#[derive(Clone, Copy, PartialEq, Eq)]
enum SubTab {
    Report,
    Logs,
    Preview,
    History,
    Settings,
}

impl SubTab {
    const ALL: [Self; 5] = [
        Self::Report,
        Self::Logs,
        Self::Preview,
        Self::History,
        Self::Settings,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Report => "Report & Send",
            Self::Logs => "Inspect Logs",
            Self::Preview => "Issue Preview",
            Self::History => "History",
            Self::Settings => "Settings",
        }
    }
}

enum BgMsg {
    Scanned(DiagnosticsBundle),
    Auth(AuthStatus),
    Submitted(String, SubmitOutcome),
}

pub struct ReportState {
    sub_tab: SubTab,
    config: ReporterConfig,
    auth: AuthStatus,
    bundle: DiagnosticsBundle,
    draft: ReportDraft,
    initialized: bool,
    scanning: bool,
    submitting: bool,
    selected_log_idx: usize,
    log_search: String,
    show_redacted: bool,
    show_token: bool,
    show_worker_code: bool,
    banner: Option<(bool, String, Option<String>)>,
    tx: Sender<BgMsg>,
    rx: Receiver<BgMsg>,
}

impl ReportState {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            sub_tab: SubTab::Report,
            config: load_config(),
            auth: AuthStatus::default(),
            bundle: DiagnosticsBundle::default(),
            draft: ReportDraft::default(),
            initialized: false,
            scanning: false,
            submitting: false,
            selected_log_idx: 0,
            log_search: String::new(),
            show_redacted: true,
            show_token: false,
            show_worker_code: false,
            banner: None,
            tx,
            rx,
        }
    }

    pub fn ensure_scanned(&mut self, ctx: &egui::Context, port: u16, conn_summary: &str) {
        if !self.initialized {
            self.initialized = true;
            self.spawn_scan(ctx, port, conn_summary);
            let tx = self.tx.clone();
            let ctx = ctx.clone();
            thread::spawn(move || {
                let auth = detect_gh_auth();
                let _ = tx.send(BgMsg::Auth(auth));
                ctx.request_repaint();
            });
        }
    }

    pub fn is_scanning(&self) -> bool {
        self.scanning
    }

    pub fn spawn_scan(&mut self, ctx: &egui::Context, port: u16, conn_summary: &str) {
        self.scanning = true;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let summary = conn_summary.to_string();
        thread::spawn(move || {
            let b = collect_diagnostics(port, &summary);
            let _ = tx.send(BgMsg::Scanned(b));
            ctx.request_repaint();
        });
    }

    fn spawn_submit(&mut self, ctx: &egui::Context, built: BuiltIssue) {
        self.submitting = true;
        self.banner = None;
        let cfg = self.config.clone();
        let auth = self.auth.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let title = built.title.clone();
        thread::spawn(move || {
            let outcome = submit_issue(&cfg, &auth, &built);
            let _ = tx.send(BgMsg::Submitted(title, outcome));
            ctx.request_repaint();
        });
    }

    pub fn poll(&mut self, ctx: &egui::Context) -> Option<String> {
        let mut toast = None;
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                BgMsg::Scanned(b) => {
                    self.bundle = b;
                    if self.selected_log_idx >= self.bundle.sections.len() {
                        self.selected_log_idx = 0;
                    }
                    self.scanning = false;
                }
                BgMsg::Auth(a) => {
                    self.auth = a;
                }
                BgMsg::Submitted(title, outcome) => {
                    self.submitting = false;
                    if let Some(body) = &outcome.copy_body_to_clipboard {
                        ctx.copy_text(body.clone());
                    }
                    let entry = history_from_outcome(&self.config.repo, &title, &outcome);
                    self.config.history.insert(0, entry);
                    if self.config.history.len() > 40 {
                        self.config.history.truncate(40);
                    }
                    let _ = save_config(&self.config);
                    self.banner = Some((
                        outcome.success,
                        outcome.message.clone(),
                        outcome.issue_url.clone(),
                    ));
                    toast = Some(outcome.message);
                }
            }
        }
        toast
    }

    /// Draws the complete Send Logs / Report Issue page inside Tonebox's main panel.
    /// Returns an optional toast message to show via Tonebox's notification bar.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        pal: &Palette,
        port: u16,
        conn_summary: &str,
    ) -> Option<String> {
        let ctx = ui.ctx().clone();
        self.ensure_scanned(&ctx, port, conn_summary);
        let mut toast = self.poll(&ctx);

        let text = pal.get("text");
        let sub = pal.get("subtext");
        let accent = pal.get("accent");
        let card = pal.get("card");
        let elevated = pal.get("main-elevated");
        let err_col = pal.get("notification-error");
        let border = with_alpha(text, 0.12);

        let built = build_issue(&self.config, &self.draft, &self.bundle);
        let mode = resolve_mode(&self.config, &self.auth);

        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            Frame::new().inner_margin(Margin::symmetric(24, 18)).show(ui, |ui| {
                // Header row
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new("Send Logs & Report Issue").font(bold(24.0)).color(text));
                        ui.label(
                            RichText::new(format!(
                                "One-click AI-agent-ready bug report straight to {} (private data automatically scrubbed)",
                                self.config.repo
                            ))
                            .font(regular(13.0))
                            .color(sub),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let status_text = match mode {
                            SubmitMode::GitHubCli => {
                                let who = self.auth.gh_account.as_deref().unwrap_or("signed in");
                                format!("● GitHub CLI ({who})")
                            }
                            SubmitMode::GitHubToken => "● GitHub API Ready".into(),
                            SubmitMode::RelayWebhook => "● Relay Ready".into(),
                            SubmitMode::Browser | SubmitMode::Auto => "● Browser Submit".into(),
                        };
                        let pill_col = if matches!(mode, SubmitMode::Browser | SubmitMode::Auto) {
                            sub
                        } else {
                            accent
                        };
                        if ui
                            .add(
                                egui::Button::new(RichText::new(status_text).font(bold(12.0)).color(pill_col))
                                    .fill(with_alpha(pill_col, 0.14))
                                    .stroke(Stroke::new(1.0, with_alpha(pill_col, 0.45)))
                                    .corner_radius(CornerRadius::same(99))
                                    .min_size(vec2(0.0, 28.0)),
                            )
                            .clicked()
                        {
                            self.sub_tab = SubTab::Settings;
                        }
                    });
                });

                ui.add_space(12.0);

                // Sub-tabs bar
                ui.horizontal(|ui| {
                    for tab in SubTab::ALL {
                        let active = self.sub_tab == tab;
                        let mut label = tab.label().to_string();
                        if tab == SubTab::History && !self.config.history.is_empty() {
                            label = format!("{} ({})", tab.label(), self.config.history.len());
                        }
                        let btn = egui::Button::new(
                            RichText::new(label)
                                .font(if active { bold(13.0) } else { regular(13.0) })
                                .color(if active { on(accent) } else { text }),
                        )
                        .fill(if active { accent } else { elevated })
                        .stroke(Stroke::new(1.0, if active { accent } else { border }))
                        .corner_radius(CornerRadius::same(8))
                        .min_size(vec2(0.0, 30.0));
                        if ui.add(btn).clicked() {
                            self.sub_tab = tab;
                        }
                    }
                });

                ui.add_space(14.0);

                // Result banner if any
                if let Some((ok, msg, url)) = self.banner.clone() {
                    let bcol = if ok { accent } else { err_col };
                    Frame::new()
                        .fill(with_alpha(bcol, 0.14))
                        .stroke(Stroke::new(1.0, bcol))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(if ok { "✓" } else { "!" }).font(bold(14.0)).color(bcol));
                                ui.label(RichText::new(&msg).font(regular(13.0)).color(text));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui
                                        .add(
                                            egui::Button::new(RichText::new("Dismiss").font(regular(12.0)).color(sub))
                                                .fill(Color32::TRANSPARENT),
                                        )
                                        .clicked()
                                    {
                                        self.banner = None;
                                    }
                                    if let Some(u) = url {
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("Open on GitHub ↗")
                                                        .font(bold(12.0))
                                                        .color(on(bcol)),
                                                )
                                                .fill(bcol)
                                                .corner_radius(CornerRadius::same(7)),
                                            )
                                            .clicked()
                                        {
                                            let _ = open_url(&u);
                                        }
                                    }
                                });
                            });
                        });
                    ui.add_space(12.0);
                }

                match self.sub_tab {
                    SubTab::Report => {
                        if let Some(t) = self.draw_report_main(ui, &ctx, pal, port, conn_summary, &built, mode, card, elevated, border, text, sub, accent, err_col) {
                            toast = Some(t);
                        }
                    }
                    SubTab::Logs => {
                        self.draw_logs_subtab(ui, card, elevated, border, text, sub, accent);
                    }
                    SubTab::Preview => {
                        if let Some(t) = self.draw_preview_subtab(ui, &ctx, &built, card, elevated, border, text, sub, accent) {
                            toast = Some(t);
                        }
                    }
                    SubTab::History => {
                        if let Some(t) = self.draw_history_subtab(ui, card, elevated, border, text, sub, accent, err_col) {
                            toast = Some(t);
                        }
                    }
                    SubTab::Settings => {
                        if let Some(t) = self.draw_settings_subtab(ui, &ctx, mode, card, elevated, border, text, sub, accent) {
                            toast = Some(t);
                        }
                    }
                }
            });
        });

        toast
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_report_main(
        &mut self,
        ui: &mut Ui,
        ctx: &egui::Context,
        _pal: &Palette,
        port: u16,
        conn_summary: &str,
        built: &BuiltIssue,
        mode: SubmitMode,
        card: Color32,
        elevated: Color32,
        border: Color32,
        text: Color32,
        sub: Color32,
        accent: Color32,
        err_col: Color32,
    ) -> Option<String> {
        let mut toast = None;
        let avail_w = ui.available_width();
        let wide = avail_w >= 820.0;
        let gap = 16.0;
        let left_w = if wide { ((avail_w - gap) * 0.56).floor() } else { avail_w };
        let right_w = if wide { (avail_w - gap - left_w).max(260.0) } else { avail_w };

        let mut draw_left = |ui: &mut Ui, this: &mut Self| {
            Frame::new()
                .fill(card)
                .stroke(Stroke::new(1.0, border))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::same(16))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new("What happened?").font(bold(16.0)).color(text));
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("Pick a category and click Send — Tonebox automatically attaches your logs, theme config, and crash data.")
                            .font(regular(12.5))
                            .color(sub),
                    );
                    ui.add_space(12.0);

                    // Category chips (2x3)
                    ui.label(RichText::new("Category").font(bold(12.0)).color(sub));
                    ui.add_space(4.0);
                    let chip_w = ((ui.available_width() - 16.0) / 3.0).floor().max(100.0);
                    for row in IssueCategory::ALL.chunks(3) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            for &cat in row {
                                let sel = this.draft.category == cat;
                                let btn = egui::Button::new(
                                    RichText::new(cat.label())
                                        .font(if sel { bold(12.0) } else { regular(12.0) })
                                        .color(if sel { accent } else { text }),
                                )
                                .fill(if sel { with_alpha(accent, 0.16) } else { elevated })
                                .stroke(Stroke::new(if sel { 1.5 } else { 1.0 }, if sel { accent } else { border }))
                                .corner_radius(CornerRadius::same(8))
                                .min_size(vec2(chip_w, 32.0));
                                if ui.add(btn).clicked() {
                                    this.draft.category = cat;
                                }
                            }
                        });
                        ui.add_space(5.0);
                    }

                    ui.add_space(6.0);
                    ui.label(RichText::new("Severity").font(bold(12.0)).color(sub));
                    ui.add_space(4.0);
                    let sev_w = ((ui.available_width() - 16.0) / 3.0).floor().max(90.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        for sev in Severity::ALL {
                            let sel = this.draft.severity == sev;
                            let scol = match sev {
                                Severity::Blocker => err_col,
                                Severity::Major => Color32::from_rgb(245, 165, 36),
                                Severity::Minor => accent,
                            };
                            let btn = egui::Button::new(
                                RichText::new(sev.label())
                                    .font(if sel { bold(12.0) } else { regular(12.0) })
                                    .color(if sel { scol } else { text }),
                            )
                            .fill(if sel { with_alpha(scol, 0.16) } else { elevated })
                            .stroke(Stroke::new(if sel { 1.5 } else { 1.0 }, if sel { scol } else { border }))
                            .corner_radius(CornerRadius::same(8))
                            .min_size(vec2(sev_w, 28.0));
                            if ui.add(btn).clicked() {
                                this.draft.severity = sev;
                            }
                        }
                    });

                    ui.add_space(10.0);
                    ui.label(RichText::new("Short title (optional — auto-filled if left blank)").font(bold(12.0)).color(sub));
                    ui.add_space(3.0);
                    ui.add(
                        TextEdit::singleline(&mut this.draft.title)
                            .hint_text(this.draft.category.default_summary())
                            .desired_width(f32::INFINITY)
                            .margin(Margin::symmetric(10, 7)),
                    );

                    ui.add_space(8.0);
                    ui.label(RichText::new("Details (optional)").font(bold(12.0)).color(sub));
                    ui.add_space(3.0);
                    ui.add(
                        TextEdit::multiline(&mut this.draft.description)
                            .hint_text("Describe what went wrong...")
                            .desired_rows(3)
                            .desired_width(f32::INFINITY)
                            .margin(Margin::symmetric(10, 7)),
                    );

                    ui.add_space(8.0);
                    ui.label(RichText::new("Steps to reproduce (optional — helps AI agents fix it faster)").font(bold(12.0)).color(sub));
                    ui.add_space(3.0);
                    ui.add(
                        TextEdit::multiline(&mut this.draft.steps)
                            .hint_text("1. Open Tonebox\n2. Click ...")
                            .desired_rows(2)
                            .desired_width(f32::INFINITY)
                            .margin(Margin::symmetric(10, 7)),
                    );

                    ui.add_space(14.0);

                    let submit_text = if this.submitting {
                        "Sending logs to GitHub…"
                    } else {
                        "Send logs as GitHub Issue"
                    };
                    let clicked = ui
                        .with_layout(Layout::top_down_justified(Align::Center), |ui| {
                            let btn = egui::Button::new(
                                RichText::new(submit_text).font(bold(15.0)).color(on(accent)),
                            )
                            .fill(accent)
                            .corner_radius(CornerRadius::same(10))
                            .min_size(vec2(ui.available_width(), 42.0));
                            ui.add_enabled(!this.submitting, btn).clicked()
                        })
                        .inner;
                    if clicked {
                        this.spawn_submit(ctx, built.clone());
                    }

                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "Via {} · {} sections · {} items redacted",
                                mode.short(),
                                built.included_sections,
                                built.redaction_stats.total()
                            ))
                            .font(regular(11.5))
                            .color(sub),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(RichText::new("Copy Markdown").font(regular(12.0)).color(text))
                                        .fill(elevated)
                                        .stroke(Stroke::new(1.0, border))
                                        .corner_radius(CornerRadius::same(7)),
                                )
                                .clicked()
                            {
                                ctx.copy_text(format!("# {}\n\n{}", built.title, built.body));
                                toast = Some("Full issue report copied to clipboard".into());
                            }
                            if ui
                                .add(
                                    egui::Button::new(RichText::new("Preview").font(regular(12.0)).color(text))
                                        .fill(elevated)
                                        .stroke(Stroke::new(1.0, border))
                                        .corner_radius(CornerRadius::same(7)),
                                )
                                .clicked()
                            {
                                this.sub_tab = SubTab::Preview;
                            }
                        });
                    });
                });
        };

        let draw_right = |ui: &mut Ui, this: &mut Self| {
            Frame::new()
                .fill(card)
                .stroke(Stroke::new(1.0, border))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::same(16))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Collected Diagnostics").font(bold(15.5)).color(text));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let lbl = if this.scanning { "Scanning…" } else { "Refresh logs" };
                            if ui
                                .add_enabled(
                                    !this.scanning,
                                    egui::Button::new(RichText::new(lbl).font(regular(12.0)).color(text))
                                        .fill(elevated)
                                        .stroke(Stroke::new(1.0, border))
                                        .corner_radius(CornerRadius::same(7)),
                                )
                                .clicked()
                            {
                                this.spawn_scan(ctx, port, conn_summary);
                            }
                            if ui
                                .add(
                                    egui::Button::new(RichText::new("Open logs folder").font(regular(12.0)).color(text))
                                        .fill(elevated)
                                        .stroke(Stroke::new(1.0, border))
                                        .corner_radius(CornerRadius::same(7)),
                                )
                                .on_hover_text(format!("Opens {}", logger::log_dir().display()))
                                .clicked()
                            {
                                let _ = open_logs_folder();
                            }
                        });
                    });
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!("Log file: {}", logger::log_path().display()))
                            .font(mono(11.0))
                            .color(sub),
                    );
                    ui.add_space(8.0);

                    let mut jump = None;
                    for (idx, sec) in this.bundle.sections.iter_mut().enumerate() {
                        Frame::new()
                            .fill(elevated)
                            .stroke(Stroke::new(1.0, border))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(10, 7))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.checkbox(&mut sec.included, "");
                                    let dot = match sec.status {
                                        SectionStatus::Ok => accent,
                                        SectionStatus::Warning => Color32::from_rgb(245, 165, 36),
                                        SectionStatus::Missing => sub,
                                    };
                                    let (r, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
                                    ui.painter().circle_filled(r.center(), 4.0, dot);
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 1.0;
                                        ui.label(
                                            RichText::new(&sec.title)
                                                .font(bold(12.5))
                                                .color(if sec.included { text } else { sub }),
                                        );
                                        ui.label(RichText::new(&sec.subtitle).font(regular(11.5)).color(sub));
                                    });
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ui
                                            .add(
                                                egui::Button::new(RichText::new("View").font(regular(11.5)).color(accent))
                                                    .fill(Color32::TRANSPARENT),
                                            )
                                            .clicked()
                                        {
                                            jump = Some(idx);
                                        }
                                    });
                                });
                            });
                        ui.add_space(5.0);
                    }
                    if let Some(i) = jump {
                        this.selected_log_idx = i;
                        this.sub_tab = SubTab::Logs;
                    }

                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(8.0);

                    ui.label(
                        RichText::new(format!(
                            "Privacy shield active: {} private item(s) scrubbed automatically",
                            built.redaction_stats.total()
                        ))
                        .font(bold(12.0))
                        .color(accent),
                    );
                    ui.label(
                        RichText::new("Usernames in file paths, tokens, cookies, emails, and external IPs are removed before upload.")
                            .font(regular(11.5))
                            .color(sub),
                    );

                    ui.add_space(10.0);
                    ui.label(RichText::new("AI-Agent suspected files for auto-fix:").font(bold(12.0)).color(text));
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        for file in this.draft.category.suspected_files() {
                            Frame::new()
                                .fill(elevated)
                                .stroke(Stroke::new(1.0, border))
                                .corner_radius(CornerRadius::same(6))
                                .inner_margin(Margin::symmetric(8, 3))
                                .show(ui, |ui| {
                                    ui.label(RichText::new(*file).font(mono(11.5)).color(text));
                                });
                        }
                    });
                });
        };

        if wide {
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(vec2(left_w, 0.0), Layout::top_down(Align::Min), |ui| {
                    draw_left(ui, self);
                });
                ui.add_space(gap);
                ui.allocate_ui_with_layout(vec2(right_w, 0.0), Layout::top_down(Align::Min), |ui| {
                    draw_right(ui, self);
                });
            });
        } else {
            draw_left(ui, self);
            ui.add_space(14.0);
            draw_right(ui, self);
        }

        toast
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_logs_subtab(
        &mut self,
        ui: &mut Ui,
        card: Color32,
        elevated: Color32,
        border: Color32,
        text: Color32,
        sub: Color32,
        accent: Color32,
    ) {
        Frame::new()
            .fill(card)
            .stroke(Stroke::new(1.0, border))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::same(16))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    for (idx, sec) in self.bundle.sections.iter().enumerate() {
                        let sel = self.selected_log_idx == idx;
                        let btn = egui::Button::new(
                            RichText::new(&sec.title)
                                .font(if sel { bold(12.0) } else { regular(12.0) })
                                .color(if sel { on(accent) } else { text }),
                        )
                        .fill(if sel { accent } else { elevated })
                        .corner_radius(CornerRadius::same(7));
                        if ui.add(btn).clicked() {
                            self.selected_log_idx = idx;
                        }
                    }
                });

                ui.add_space(10.0);

                ui.horizontal(|ui| {
                    ui.add(
                        TextEdit::singleline(&mut self.log_search)
                            .hint_text("Filter log lines...")
                            .desired_width(240.0),
                    );
                    ui.checkbox(&mut self.show_redacted, "Show privacy-redacted view");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(RichText::new("Open logs folder").font(regular(12.0)).color(text))
                                    .fill(elevated)
                                    .stroke(Stroke::new(1.0, border))
                                    .corner_radius(CornerRadius::same(7)),
                            )
                            .on_hover_text(format!("Opens {}", logger::log_dir().display()))
                            .clicked()
                        {
                            let _ = open_logs_folder();
                        }
                    });
                });

                ui.add_space(8.0);

                if let Some(sec) = self.bundle.sections.get(self.selected_log_idx) {
                    if let Some(path) = &sec.source_path {
                        let shown_path = if self.show_redacted {
                            redact_text(path, &self.config.redaction).0
                        } else {
                            path.clone()
                        };
                        ui.label(
                            RichText::new(format!("[{}] {}", sec.id, shown_path))
                                .font(mono(11.0))
                                .color(sub),
                        );
                        ui.add_space(4.0);
                    }
                    let body = if self.show_redacted {
                        redact_text(&sec.raw_content, &self.config.redaction).0
                    } else {
                        sec.raw_content.clone()
                    };
                    let shown = if self.log_search.trim().is_empty() {
                        body
                    } else {
                        let q = self.log_search.to_ascii_lowercase();
                        let lines: Vec<&str> = body
                            .lines()
                            .filter(|l| l.to_ascii_lowercase().contains(&q))
                            .collect();
                        if lines.is_empty() {
                            "No matching lines.".into()
                        } else {
                            lines.join("\n")
                        }
                    };
                    Frame::new()
                        .fill(elevated)
                        .stroke(Stroke::new(1.0, border))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(12))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ScrollArea::both().max_height(420.0).show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.add(
                                    egui::Label::new(RichText::new(shown).font(mono(12.0)).color(text))
                                        .selectable(true),
                                );
                            });
                        });
                } else {
                    ui.label(RichText::new("No log sections collected yet.").font(regular(13.0)).color(sub));
                }
            });
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_preview_subtab(
        &mut self,
        ui: &mut Ui,
        ctx: &egui::Context,
        built: &BuiltIssue,
        card: Color32,
        elevated: Color32,
        border: Color32,
        text: Color32,
        sub: Color32,
        accent: Color32,
    ) -> Option<String> {
        let mut toast = None;
        Frame::new()
            .fill(card)
            .stroke(Stroke::new(1.0, border))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::same(16))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&built.title).font(bold(15.0)).color(text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add_enabled(
                                !self.submitting,
                                egui::Button::new(RichText::new("Send now").font(bold(12.5)).color(on(accent)))
                                    .fill(accent)
                                    .corner_radius(CornerRadius::same(7)),
                            )
                            .clicked()
                        {
                            self.spawn_submit(ctx, built.clone());
                        }
                        if ui
                            .add(
                                egui::Button::new(RichText::new("Copy Markdown").font(regular(12.0)).color(text))
                                    .fill(elevated)
                                    .stroke(Stroke::new(1.0, border))
                                    .corner_radius(CornerRadius::same(7)),
                            )
                            .clicked()
                        {
                            ctx.copy_text(format!("# {}\n\n{}", built.title, built.body));
                            toast = Some("Issue Markdown copied to clipboard".into());
                        }
                    });
                });
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!(
                        "Labels: {}  ·  {} chars  ·  {} items redacted",
                        built.labels.join(", "),
                        built.body.len(),
                        built.redaction_stats.total()
                    ))
                    .font(regular(12.0))
                    .color(sub),
                );
                ui.add_space(10.0);

                Frame::new()
                    .fill(elevated)
                    .stroke(Stroke::new(1.0, border))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.add(
                                egui::Label::new(RichText::new(&built.body).font(mono(12.0)).color(text))
                                    .selectable(true)
                                    .wrap(),
                            );
                        });
                    });
            });
        toast
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_history_subtab(
        &mut self,
        ui: &mut Ui,
        card: Color32,
        elevated: Color32,
        border: Color32,
        text: Color32,
        sub: Color32,
        accent: Color32,
        err_col: Color32,
    ) -> Option<String> {
        let mut toast = None;
        Frame::new()
            .fill(card)
            .stroke(Stroke::new(1.0, border))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::same(16))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Submitted Issues").font(bold(15.5)).color(text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if !self.config.history.is_empty()
                            && ui
                                .add(
                                    egui::Button::new(RichText::new("Clear history").font(regular(12.0)).color(text))
                                        .fill(elevated)
                                        .stroke(Stroke::new(1.0, border)),
                                )
                                .clicked()
                        {
                            self.config.history.clear();
                            let _ = save_config(&self.config);
                            toast = Some("History cleared".into());
                        }
                    });
                });
                ui.add_space(10.0);

                if self.config.history.is_empty() {
                    ui.label(
                        RichText::new("No log reports sent yet. Sent issues will appear here with direct GitHub links.")
                            .font(regular(13.0))
                            .color(sub),
                    );
                    return;
                }

                for entry in &self.config.history {
                    Frame::new()
                        .fill(elevated)
                        .stroke(Stroke::new(1.0, border))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(12, 9))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let col = if entry.success { accent } else { err_col };
                                ui.label(
                                    RichText::new(if entry.success { "SENT" } else { "FAILED" })
                                        .font(bold(11.0))
                                        .color(col),
                                );
                                if let Some(n) = entry.issue_number {
                                    ui.label(RichText::new(format!("#{n}")).font(bold(12.5)).color(accent));
                                }
                                ui.label(RichText::new(&entry.title).font(bold(13.0)).color(text));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if let Some(u) = &entry.issue_url {
                                        if ui
                                            .add(
                                                egui::Button::new(RichText::new("Open ↗").font(regular(12.0)).color(accent))
                                                    .fill(Color32::TRANSPARENT),
                                            )
                                            .clicked()
                                        {
                                            let _ = open_url(u);
                                        }
                                    }
                                    ui.label(
                                        RichText::new(format!("{} · {}", entry.method, entry.timestamp_utc))
                                            .font(regular(11.5))
                                            .color(sub),
                                    );
                                });
                            });
                            ui.label(RichText::new(&entry.message).font(regular(12.0)).color(sub));
                        });
                    ui.add_space(6.0);
                }
            });
        toast
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_settings_subtab(
        &mut self,
        ui: &mut Ui,
        ctx: &egui::Context,
        mode: SubmitMode,
        card: Color32,
        elevated: Color32,
        border: Color32,
        text: Color32,
        sub: Color32,
        accent: Color32,
    ) -> Option<String> {
        let mut toast = None;
        Frame::new()
            .fill(card)
            .stroke(Stroke::new(1.0, border))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::same(16))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new("GitHub Reporter Settings").font(bold(15.5)).color(text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(RichText::new("Save settings").font(bold(12.5)).color(on(accent)))
                                    .fill(accent)
                                    .corner_radius(CornerRadius::same(7)),
                            )
                            .clicked()
                        {
                            match save_config(&self.config) {
                                Ok(()) => toast = Some("Log reporter settings saved".into()),
                                Err(e) => self.banner = Some((false, e, None)),
                            }
                        }
                    });
                });

                ui.add_space(12.0);
                ui.label(RichText::new("Target GitHub repository").font(bold(12.0)).color(sub));
                ui.add(TextEdit::singleline(&mut self.config.repo).desired_width(340.0));

                ui.add_space(10.0);
                ui.label(RichText::new("Submission method").font(bold(12.0)).color(sub));
                egui::ComboBox::from_id_salt("tonebox_report_mode")
                    .selected_text(self.config.mode.label())
                    .width(340.0)
                    .show_ui(ui, |ui| {
                        for m in SubmitMode::ALL {
                            ui.selectable_value(&mut self.config.mode, m, m.label());
                        }
                    });
                ui.label(
                    RichText::new(format!("Active resolved mode: {}", mode.label()))
                        .font(regular(11.5))
                        .color(sub),
                );

                ui.add_space(12.0);
                ui.label(RichText::new("GitHub Token (optional — direct API without gh CLI)").font(bold(12.0)).color(text));
                ui.horizontal(|ui| {
                    ui.add(
                        TextEdit::singleline(&mut self.config.github_token)
                            .password(!self.show_token)
                            .hint_text("github_pat_... (Issues: Read & Write)")
                            .desired_width(340.0),
                    );
                    ui.checkbox(&mut self.show_token, "Show");
                });

                ui.add_space(12.0);
                ui.label(RichText::new("Relay Webhook URL (lets users without GitHub accounts submit with 1 click)").font(bold(12.0)).color(text));
                ui.horizontal(|ui| {
                    ui.add(
                        TextEdit::singleline(&mut self.config.relay_url)
                            .hint_text("https://tonebox-logs.your-worker.workers.dev")
                            .desired_width(340.0),
                    );
                    ui.add(
                        TextEdit::singleline(&mut self.config.relay_secret)
                            .password(true)
                            .hint_text("Optional X-Tonebox-Key")
                            .desired_width(180.0),
                    );
                });
                ui.add_space(5.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(if self.show_worker_code {
                                    "Hide Cloudflare Worker template"
                                } else {
                                    "Show Cloudflare Worker Relay code"
                                })
                                .font(regular(12.0))
                                .color(text),
                            )
                            .fill(elevated)
                            .stroke(Stroke::new(1.0, border)),
                        )
                        .clicked()
                    {
                        self.show_worker_code = !self.show_worker_code;
                    }
                    if self.show_worker_code
                        && ui
                            .add(
                                egui::Button::new(RichText::new("Copy Worker code").font(regular(12.0)).color(accent))
                                    .fill(elevated)
                                    .stroke(Stroke::new(1.0, border)),
                            )
                            .clicked()
                    {
                        ctx.copy_text(RELAY_WORKER_TEMPLATE.to_string());
                        toast = Some("Cloudflare Worker template copied".into());
                    }
                });
                if self.show_worker_code {
                    ui.add_space(6.0);
                    Frame::new()
                        .fill(elevated)
                        .stroke(Stroke::new(1.0, border))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(RELAY_WORKER_TEMPLATE)
                                            .font(mono(11.5))
                                            .color(text),
                                    )
                                    .selectable(true),
                                );
                            });
                        });
                }

                ui.add_space(12.0);
                ui.separator();
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Default labels (comma-separated):").font(regular(12.0)).color(sub));
                    ui.add(TextEdit::singleline(&mut self.config.labels_csv).desired_width(200.0));
                });
                ui.checkbox(&mut self.config.include_ai_hints, "Include AI-agent fix checklist & suspected source files");
                ui.checkbox(&mut self.config.redaction.mask_usernames, "Scrub OS usernames in file paths");
                ui.checkbox(&mut self.config.redaction.mask_tokens, "Scrub tokens, API keys, and Spotify cookies");
                ui.checkbox(&mut self.config.redaction.mask_emails, "Scrub email addresses");
                ui.checkbox(&mut self.config.redaction.mask_ips, "Scrub external IP addresses");
            });
        toast
    }
}
