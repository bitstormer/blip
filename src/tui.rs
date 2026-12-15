use std::io;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Padding, Paragraph};
use ratatui::{Frame, Terminal};

use crate::constants::{
    build_logo_lines, format_edge_node, glyph, logo_dots, mask_iface, pulse_bars, render_sparkline,
    render_thick_bar, split_legacy_iface_vpn, to_ascii, use_unicode, SIZE_PRESETS, VERSION,
};
use crate::engine::{SpeedTestRunner, TestError, TestPhase, TestResult};
use crate::history::{HistoryRow, HistoryStore};
use crate::theme::{next_theme, TuiColors};
use crate::update::{
    auto_update_check_enabled, channel_label, check_for_update, copy_to_clipboard,
    default_update_cache_path, detect_install_channel, open_url, release_notes_enabled,
    remember_update_prompt, should_auto_prompt_update, update_badge_text, upgrade_command,
    UpdateInfo,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ModalKind {
    None,
    Detail,
    Update,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TrendsMode {
    Speed,
    Latency,
}

pub struct BlipTuiApp {
    runner: SpeedTestRunner,
    store: HistoryStore,
    rows: Vec<HistoryRow>,
    selected_idx: usize,
    scroll_offset: usize,
    size_idx: usize,
    privacy: bool,
    no_color: bool,
    theme: String,
    trends_mode: TrendsMode,
    modal: ModalKind,
    testing: bool,
    tick: usize,
    test_rx: Option<mpsc::Receiver<Result<TestResult, TestError>>>,
    update_rx: Option<mpsc::Receiver<UpdateInfo>>,
    update_info: Option<UpdateInfo>,
    update_prompted: bool,
    clipboard_msg: Option<(String, Instant)>,
    check_updates: bool,
}

impl BlipTuiApp {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        db_path: PathBuf,
        size_idx: usize,
        privacy: bool,
        no_color: bool,
        theme: String,
        check_updates: bool,
    ) -> rusqlite::Result<Self> {
        let store = HistoryStore::open(&db_path)?;
        let rows = store.fetch_all().unwrap_or_default();
        let runner = SpeedTestRunner::new();

        // Spawn background metadata fetch
        let meta_runner = runner.clone();
        std::thread::spawn(move || {
            meta_runner.fetch_network_meta();
        });

        // Spawn background update check if enabled
        let update_rx = if check_updates && auto_update_check_enabled() {
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let info = check_for_update(false, true, &default_update_cache_path(), None);
                let _ = tx.send(info);
            });
            Some(rx)
        } else {
            None
        };

        Ok(Self {
            runner,
            store,
            rows,
            selected_idx: 0,
            scroll_offset: 0,
            size_idx,
            privacy,
            no_color,
            theme,
            trends_mode: TrendsMode::Speed,
            modal: ModalKind::None,
            testing: false,
            tick: 0,
            test_rx: None,
            update_rx,
            update_info: None,
            update_prompted: false,
            clipboard_msg: None,
            check_updates,
        })
    }

    fn start_test(&mut self) {
        if self.testing {
            return;
        }
        self.testing = true;
        self.runner.reset_cancel();
        {
            let mut st = self.runner.state.lock().unwrap();
            st.phase = TestPhase::Ping;
            st.progress = 0.05;
            st.status = "Starting speed test...".to_string();
            st.ping_val = "--".to_string();
            st.down_val = "--".to_string();
            st.up_val = "--".to_string();
            st.live_down_samples.clear();
            st.live_up_samples.clear();
        }
        let preset = SIZE_PRESETS[self.size_idx];
        let worker_runner = self.runner.clone();
        let (tx, rx) = mpsc::channel();
        self.test_rx = Some(rx);
        std::thread::spawn(move || {
            let res = worker_runner.run_test(preset.down_bytes, preset.up_bytes);
            let _ = tx.send(res);
        });
    }

    fn poll_background(&mut self, term_w: u16, term_h: u16) {
        if let Some(ref rx) = self.test_rx {
            if let Ok(res) = rx.try_recv() {
                self.testing = false;
                self.test_rx = None;
                match res {
                    Ok(r) => {
                        let st_snap = self.runner.snapshot();
                        let _ = self.store.save(
                            r.ping_ms,
                            r.down_mbps,
                            r.up_mbps,
                            &st_snap.isp,
                            &st_snap.location,
                            &st_snap.ip,
                            &st_snap.iface_summary,
                            &st_snap.vpn_name,
                            r.actual_down_mb,
                            r.actual_up_mb,
                            &st_snap.colo_display,
                        );
                        self.rows = self.store.fetch_all().unwrap_or_default();
                        self.selected_idx = 0;
                        self.scroll_offset = 0;

                        let mut st = self.runner.state.lock().unwrap();
                        st.phase = TestPhase::Done;
                        st.progress = 1.0;
                        st.ping_val = format!("{:.1}", r.ping_ms);
                        st.down_val = format!("{:.2}", r.down_mbps);
                        st.up_val = format!("{:.2}", r.up_mbps);
                        st.status = "Test complete — Press [r] to run again".to_string();
                    }
                    Err(TestError::Cancelled) => {
                        let mut st = self.runner.state.lock().unwrap();
                        st.phase = TestPhase::Idle;
                        st.progress = 0.0;
                        st.status = "Test cancelled — Press [r] to run speed test".to_string();
                    }
                    Err(e) => {
                        let mut st = self.runner.state.lock().unwrap();
                        st.phase = TestPhase::Error;
                        st.progress = 0.0;
                        st.status = format!("Error: {e}");
                    }
                }
            }
        }

        if let Some(ref rx) = self.update_rx {
            if let Ok(info) = rx.try_recv() {
                self.update_info = Some(info);
                self.update_rx = None;
            }
        }

        if should_auto_prompt_update(
            self.update_info.as_ref(),
            self.update_prompted,
            self.testing,
            self.modal != ModalKind::None,
            term_h,
            term_w,
        ) {
            self.update_prompted = true;
            self.modal = ModalKind::Update;
            if let Some(latest) = self.update_info.as_ref().and_then(|u| u.latest.as_ref()) {
                remember_update_prompt(latest, false, &default_update_cache_path());
            }
        }

        if let Some((_, at)) = self.clipboard_msg {
            if at.elapsed() > Duration::from_secs(3) {
                self.clipboard_msg = None;
            }
        }
    }

    fn handle_key(&mut self, code: KeyCode) -> bool {
        if self.modal == ModalKind::Detail {
            match code {
                KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q' | 'Q' | 'c' | 'C') => {
                    self.modal = ModalKind::None;
                }
                KeyCode::Up | KeyCode::Left => {
                    if !self.rows.is_empty() {
                        self.selected_idx = if self.selected_idx == 0 {
                            self.rows.len() - 1
                        } else {
                            self.selected_idx - 1
                        };
                    }
                }
                KeyCode::Down | KeyCode::Right => {
                    if !self.rows.is_empty() {
                        self.selected_idx = (self.selected_idx + 1) % self.rows.len();
                    }
                }
                KeyCode::Char('p' | 'P') => {
                    self.privacy = !self.privacy;
                }
                _ => {}
            }
            return false;
        }

        if self.modal == ModalKind::Update {
            match code {
                KeyCode::Esc | KeyCode::Char('q' | 'Q') => {
                    self.modal = ModalKind::None;
                }
                KeyCode::Char('c' | 'C') => {
                    let cmd = upgrade_command(&detect_install_channel());
                    let msg = if copy_to_clipboard(&cmd) {
                        "Copied upgrade command to clipboard!".to_string()
                    } else {
                        "Clipboard unavailable — copy command manually".to_string()
                    };
                    self.clipboard_msg = Some((msg, Instant::now()));
                }
                KeyCode::Char('r' | 'R') => {
                    if let Some(latest) = self.update_info.as_ref().and_then(|u| u.latest.as_ref())
                    {
                        remember_update_prompt(latest, true, &default_update_cache_path());
                    }
                    self.modal = ModalKind::None;
                }
                KeyCode::Enter => {
                    if release_notes_enabled() {
                        if let Some(url) = self.update_info.as_ref().and_then(|u| u.url.as_ref()) {
                            let _ = open_url(url);
                        }
                    } else {
                        self.modal = ModalKind::None;
                    }
                }
                _ => {}
            }
            return false;
        }

        match code {
            KeyCode::Char('q' | 'Q') => return true,
            KeyCode::Esc => {
                if self.testing {
                    self.runner.cancel();
                    if let Ok(mut st) = self.runner.state.lock() {
                        st.status = "Cancelling test...".to_string();
                    }
                }
            }
            KeyCode::Char('r' | 'R') => {
                self.start_test();
            }
            KeyCode::Char('s' | 'S') => {
                if !self.testing {
                    self.size_idx = (self.size_idx + 1) % SIZE_PRESETS.len();
                    let p = SIZE_PRESETS[self.size_idx];
                    if let Ok(mut st) = self.runner.state.lock() {
                        st.status = to_ascii(&format!(
                            "Test payload set to {} ({} MB ↓ / {} MB ↑)",
                            p.label,
                            p.down_bytes / 1_000_000,
                            p.up_bytes / 1_000_000
                        ));
                    }
                }
            }
            KeyCode::Char('p' | 'P') => {
                self.privacy = !self.privacy;
                if !self.testing {
                    let msg = if self.privacy {
                        "Privacy Mode enabled (PII masked)"
                    } else {
                        "Privacy Mode disabled"
                    };
                    if let Ok(mut st) = self.runner.state.lock() {
                        st.status = msg.to_string();
                    }
                }
            }
            KeyCode::Char('c' | 'C') => {
                self.theme = next_theme(&self.theme).to_string();
                if !self.testing {
                    if let Ok(mut st) = self.runner.state.lock() {
                        st.status = format!("Theme: {}", self.theme);
                    }
                }
            }
            KeyCode::Char('t' | 'T') => {
                self.trends_mode = match self.trends_mode {
                    TrendsMode::Speed => TrendsMode::Latency,
                    TrendsMode::Latency => TrendsMode::Speed,
                };
                if !self.testing {
                    let lbl = match self.trends_mode {
                        TrendsMode::Latency => "Latency & Jitter",
                        TrendsMode::Speed => "Download & Upload",
                    };
                    if let Ok(mut st) = self.runner.state.lock() {
                        st.status = format!("Trends view: {lbl}");
                    }
                }
            }
            KeyCode::Char('u' | 'U') => {
                if self.check_updates && self.update_info.is_none() {
                    let info = check_for_update(false, true, &default_update_cache_path(), None);
                    self.update_info = Some(info);
                }
                if let Some(ref info) = self.update_info {
                    if info.update_available {
                        self.modal = ModalKind::Update;
                    } else if let Some(ref latest) = info.latest {
                        if let Ok(mut st) = self.runner.state.lock() {
                            st.status = format!("blip v{VERSION} is up to date (latest {latest})");
                        }
                    } else if let Ok(mut st) = self.runner.state.lock() {
                        st.status = format!(
                            "Could not check for updates — {}/latest",
                            crate::update::RELEASES_URL
                        );
                    }
                } else if let Ok(mut st) = self.runner.state.lock() {
                    st.status = format!(
                        "Could not check for updates — {}/latest",
                        crate::update::RELEASES_URL
                    );
                }
            }
            KeyCode::Enter => {
                if !self.rows.is_empty() {
                    self.modal = ModalKind::Detail;
                }
            }
            KeyCode::Char('d' | 'D') => {
                if !self.rows.is_empty() && self.selected_idx < self.rows.len() {
                    let id = self.rows[self.selected_idx].id;
                    let _ = self.store.delete(id);
                    self.rows = self.store.fetch_all().unwrap_or_default();
                    if self.selected_idx >= self.rows.len() && !self.rows.is_empty() {
                        self.selected_idx = self.rows.len() - 1;
                    }
                    if !self.testing {
                        if let Ok(mut st) = self.runner.state.lock() {
                            st.status = format!("Deleted run #{id} from history.");
                        }
                    }
                }
            }
            KeyCode::Up => {
                if self.selected_idx > 0 {
                    self.selected_idx -= 1;
                }
            }
            KeyCode::Down if self.selected_idx + 1 < self.rows.len() => {
                self.selected_idx += 1;
            }
            _ => {}
        }
        false
    }

    fn render(&mut self, f: &mut Frame) {
        let area = f.area();
        let colors = TuiColors::from_theme(&self.theme, self.no_color);
        let border_type = if use_unicode() {
            BorderType::Rounded
        } else {
            BorderType::Plain
        };

        // Terminal dimension guard: 82x27
        if area.width < 82 || area.height < 27 {
            if area.height < 4 {
                let msg = format!(
                    "Terminal too small: {}x{} (min 82x27)",
                    area.width, area.height
                );
                let p = Paragraph::new(msg)
                    .style(Style::default().fg(colors.warn))
                    .alignment(Alignment::Center);
                f.render_widget(p, area);
            } else {
                let lines = vec![
                    Line::from(Span::styled(
                        "Terminal window too small",
                        Style::default()
                            .fg(colors.warn)
                            .add_modifier(Modifier::BOLD),
                    )),
                    Line::from(Span::styled(
                        format!("Current : {}x{}", area.width, area.height),
                        Style::default()
                            .fg(colors.white)
                            .add_modifier(Modifier::BOLD),
                    )),
                    Line::from(Span::styled(
                        "Minimum : 82x27",
                        Style::default().fg(colors.muted),
                    )),
                ];
                let y = area.height.saturating_sub(3) / 2;
                let rect = Rect::new(0, y, area.width, 3);
                f.render_widget(Paragraph::new(lines).alignment(Alignment::Center), rect);
            }
            return;
        }

        let st = self.runner.snapshot();
        let margin = 2u16;
        let inner = Rect::new(
            area.x + margin,
            area.y,
            area.width.saturating_sub(margin * 2),
            area.height,
        );

        let bar_height = if area.height >= 30 { 3 } else { 2 };
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(1),          // top padding
                Constraint::Length(6),          // header (y=1..6)
                Constraint::Length(6),          // profile split (y=7..12)
                Constraint::Length(4),          // metric cards (y=13..16)
                Constraint::Length(bar_height), // progress + status
                Constraint::Min(5),             // history browser
                Constraint::Length(1),          // footer keybinds
            ])
            .split(inner);

        self.render_header(f, chunks[1], &st, &colors, border_type);
        self.render_profile(f, chunks[2], &st, &colors, border_type);
        self.render_metrics(f, chunks[3], &st, &colors, border_type);
        self.render_progress(f, chunks[4], &st, &colors);
        self.render_history(f, chunks[5], &colors, border_type);
        self.render_footer(f, chunks[6], &colors);

        match self.modal {
            ModalKind::Detail => self.render_detail_modal(f, area, &colors, border_type),
            ModalKind::Update => self.render_update_modal(f, area, &colors, border_type),
            ModalKind::None => {}
        }
    }

    fn render_header(
        &self,
        f: &mut Frame,
        area: Rect,
        st: &crate::engine::RunnerState,
        colors: &TuiColors,
        border_type: BorderType,
    ) {
        let dot = if self.testing {
            logo_dots()[self.tick % 4]
        } else {
            "●"
        };
        let logo_lines = build_logo_lines(dot);
        let logo_col = match st.phase {
            TestPhase::Ping | TestPhase::Error => colors.warn,
            TestPhase::Download | TestPhase::Done => colors.down,
            TestPhase::Upload => colors.up,
            TestPhase::Idle => colors.white,
        };

        // Left: 5-row logo + row 6 signature
        for (i, line) in logo_lines.iter().enumerate() {
            let rect = Rect::new(area.x, area.y + i as u16, 23.min(area.width), 1);
            f.render_widget(
                Paragraph::new(Span::styled(
                    line.as_str(),
                    Style::default().fg(logo_col).add_modifier(Modifier::BOLD),
                )),
                rect,
            );
        }

        // Animated equalizer beside logo when testing
        let info_x = area.x + 24;
        let meta_x = if self.testing && area.width >= 30 {
            let bars = pulse_bars()[self.tick % 4];
            for (i, bar) in bars.iter().enumerate() {
                let rect = Rect::new(info_x, area.y + 1 + i as u16, 3, 1);
                f.render_widget(
                    Paragraph::new(Span::styled(
                        *bar,
                        Style::default().fg(logo_col).add_modifier(Modifier::BOLD),
                    )),
                    rect,
                );
            }
            info_x + 5
        } else {
            info_x
        };

        // Row 6 signature
        let sig_line = Line::from(vec![
            Span::styled("made with ", Style::default().fg(colors.muted)),
            Span::styled(
                glyph("heart"),
                Style::default()
                    .fg(colors.warn)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(" by ", Style::default().fg(colors.muted)),
            Span::styled("picogeeks.com", Style::default().fg(colors.accent)),
        ]);
        f.render_widget(
            Paragraph::new(sig_line),
            Rect::new(area.x, area.y + 5, 30.min(area.width), 1),
        );

        // Update badge right-aligned on y=area.y+5
        let badge = update_badge_text(self.update_info.as_ref());
        if !badge.is_empty() && area.width > 30 + badge.chars().count() as u16 {
            let b_ascii = to_ascii(&badge);
            let bw = b_ascii.chars().count() as u16;
            let bx = area.x + area.width.saturating_sub(bw);
            f.render_widget(
                Paragraph::new(Span::styled(
                    b_ascii,
                    Style::default()
                        .fg(colors.warn)
                        .add_modifier(Modifier::BOLD),
                )),
                Rect::new(bx, area.y + 5, bw, 1),
            );
        }

        // Center info block
        let show_trends = area.width >= 94;
        let trends_w = if show_trends {
            (area.width as usize / 3).clamp(26, 34) as u16
        } else {
            0
        };
        let trends_x = area.x + area.width.saturating_sub(trends_w);
        let meta_max_w = if show_trends {
            trends_x.saturating_sub(meta_x + 2)
        } else {
            (area.x + area.width).saturating_sub(meta_x)
        };
        if meta_max_w > 10 {
            let preset = SIZE_PRESETS[self.size_idx];
            if self.privacy {
                let banner = to_ascii(&format!("{} PRIVACY MODE ACTIVE", glyph("lock")));
                f.render_widget(
                    Paragraph::new(Line::from(vec![
                        Span::styled(
                            banner,
                            Style::default()
                                .fg(colors.warn)
                                .add_modifier(Modifier::BOLD),
                        ),
                        Span::styled(
                            to_ascii(&format!("  • v{VERSION}")),
                            Style::default().fg(colors.muted),
                        ),
                    ])),
                    Rect::new(meta_x, area.y, meta_max_w, 1),
                );
            } else {
                f.render_widget(
                    Paragraph::new(Line::from(vec![
                        Span::styled(format!("v{VERSION}"), Style::default().fg(colors.muted)),
                        Span::styled(to_ascii("  • "), Style::default().fg(colors.muted)),
                        Span::styled(
                            to_ascii(&format!("{} {}", glyph("theme"), self.theme)),
                            Style::default().fg(colors.accent),
                        ),
                    ])),
                    Rect::new(meta_x, area.y, meta_max_w, 1),
                );
            }
            f.render_widget(
                Paragraph::new(Span::styled(
                    "bandwidth & latency monitor",
                    Style::default().fg(colors.muted),
                )),
                Rect::new(meta_x, area.y + 1, meta_max_w, 1),
            );
            let disp_iface = if self.privacy {
                mask_iface(&st.iface_summary)
            } else {
                st.iface_summary.clone()
            };
            f.render_widget(
                Paragraph::new(Span::styled(
                    to_ascii(&format!("Interface: {disp_iface}")),
                    Style::default().fg(colors.accent),
                )),
                Rect::new(meta_x, area.y + 2, meta_max_w, 1),
            );
            let disp_vpn = if st.vpn_name.is_empty() {
                String::new()
            } else if self.privacy {
                "░░░".to_string()
            } else {
                st.vpn_name.clone()
            };
            f.render_widget(
                Paragraph::new(Span::styled(
                    format!("VPN      : {disp_vpn}"),
                    Style::default().fg(colors.accent),
                )),
                Rect::new(meta_x, area.y + 3, meta_max_w, 1),
            );
            f.render_widget(
                Paragraph::new(Span::styled(
                    to_ascii(&format!(
                        "Payload  : {} MB ↓ / {} MB ↑",
                        preset.down_bytes / 1_000_000,
                        preset.up_bytes / 1_000_000
                    )),
                    Style::default().fg(colors.muted),
                )),
                Rect::new(meta_x, area.y + 4, meta_max_w, 1),
            );
        }

        // Right: 5-line SPEED TRENDS / LIVE TRENDS box
        if show_trends {
            let trends_rect = Rect::new(trends_x, area.y, trends_w, 5);
            let title = if self.testing {
                " LIVE TRENDS "
            } else if self.trends_mode == TrendsMode::Speed {
                " SPEED TRENDS "
            } else {
                " LATENCY TRENDS "
            };
            let block = Block::default()
                .borders(Borders::ALL)
                .border_type(border_type)
                .padding(Padding::horizontal(1))
                .border_style(Style::default().fg(colors.accent))
                .title(Span::styled(
                    title,
                    Style::default()
                        .fg(colors.accent)
                        .add_modifier(Modifier::BOLD),
                ));
            let inner_t = block.inner(trends_rect);
            f.render_widget(block, trends_rect);

            let spark_w = (inner_t.width as usize).saturating_sub(11).max(6);
            let samples_per_cell = if use_unicode() { 2 } else { 1 };
            let max_samples = spark_w * samples_per_cell;

            if self.testing {
                let d_samples: Vec<f64> = st
                    .live_down_samples
                    .iter()
                    .rev()
                    .take(max_samples)
                    .copied()
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                let u_samples: Vec<f64> = st
                    .live_up_samples
                    .iter()
                    .rev()
                    .take(max_samples)
                    .copied()
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                let d_peak = d_samples.iter().copied().fold(0.0_f64, f64::max);
                let u_peak = u_samples.iter().copied().fold(0.0_f64, f64::max);
                let d_spark = if d_samples.is_empty() {
                    "waiting...".to_string()
                } else {
                    render_sparkline(&d_samples, Some(d_peak.max(1.0)), 0.0)
                };
                let u_spark = if u_samples.is_empty() {
                    "waiting...".to_string()
                } else {
                    render_sparkline(&u_samples, Some(u_peak.max(1.0)), 0.0)
                };
                let status_r = if st.phase == TestPhase::Ping {
                    Span::styled(
                        format!("ping {}ms", st.ping_val),
                        Style::default().fg(colors.warn),
                    )
                } else {
                    Span::styled(
                        to_ascii(&format!("↓{} ↑{}", st.down_val, st.up_val)),
                        Style::default().fg(colors.down),
                    )
                };
                let lines = vec![
                    Line::from(vec![
                        Span::styled(to_ascii("↓ "), Style::default().fg(colors.down)),
                        Span::styled(
                            format!("{:>w$}", d_spark, w = spark_w),
                            Style::default().fg(colors.down),
                        ),
                        Span::styled(
                            format!(" max {:>3.0}", d_peak),
                            Style::default().fg(colors.muted),
                        ),
                    ]),
                    Line::from(vec![
                        Span::styled(to_ascii("↑ "), Style::default().fg(colors.up)),
                        Span::styled(
                            format!("{:>w$}", u_spark, w = spark_w),
                            Style::default().fg(colors.up),
                        ),
                        Span::styled(
                            format!(" max {:>3.0}", u_peak),
                            Style::default().fg(colors.muted),
                        ),
                    ]),
                    Line::from(vec![
                        Span::styled(
                            "LIVE ",
                            Style::default()
                                .fg(colors.accent)
                                .add_modifier(Modifier::BOLD),
                        ),
                        status_r,
                    ]),
                ];
                f.render_widget(Paragraph::new(lines), inner_t);
            } else if !self.rows.is_empty() {
                let sample_count = self.rows.len().min(max_samples);
                let win_start = if self.selected_idx >= sample_count {
                    (self.selected_idx + 1 - sample_count)
                        .min(self.rows.len().saturating_sub(sample_count))
                } else {
                    0
                };
                let chron: Vec<&HistoryRow> = self.rows[win_start..win_start + sample_count]
                    .iter()
                    .rev()
                    .collect();
                let rel_idx = self.selected_idx.saturating_sub(win_start);
                let offset = sample_count % samples_per_cell;
                let cell_count = sample_count.div_ceil(samples_per_cell);
                let sel_cell_idx = ((sample_count - 1 - rel_idx) + offset) / samples_per_cell;
                let pad_left = spark_w.saturating_sub(cell_count);
                let sel = &self.rows[self.selected_idx];

                let render_row_spans = |lbl: &str,
                                        vals: &[f64],
                                        col: ratatui::style::Color,
                                        relative: bool|
                 -> Line<'static> {
                    let peak = vals.iter().copied().fold(0.0_f64, f64::max);
                    let min_v = vals.iter().copied().fold(f64::INFINITY, f64::min);
                    let floor = if relative && peak > min_v { min_v } else { 0.0 };
                    let spark = render_sparkline(vals, Some(peak.max(1.0)), floor);
                    let mut spans = vec![
                        Span::styled(
                            to_ascii(&format!("{lbl} ")),
                            Style::default().fg(col).add_modifier(Modifier::BOLD),
                        ),
                        Span::raw(" ".repeat(pad_left)),
                    ];
                    for (idx, ch) in spark.chars().enumerate() {
                        let style = if sel_cell_idx == idx {
                            Style::default()
                                .fg(col)
                                .add_modifier(Modifier::BOLD | Modifier::REVERSED)
                        } else {
                            Style::default().fg(col)
                        };
                        spans.push(Span::styled(ch.to_string(), style));
                    }
                    spans.push(Span::styled(
                        format!(" max {:>3.0}", peak),
                        Style::default().fg(colors.muted),
                    ));
                    Line::from(spans)
                };

                let mut lines = if self.trends_mode == TrendsMode::Speed {
                    let downs: Vec<f64> = chron.iter().map(|r| r.download_mbps).collect();
                    let ups: Vec<f64> = chron.iter().map(|r| r.upload_mbps).collect();
                    vec![
                        render_row_spans("↓", &downs, colors.down, false),
                        render_row_spans("↑", &ups, colors.up, false),
                    ]
                } else {
                    let pings: Vec<f64> = chron.iter().map(|r| r.ping_ms).collect();
                    let jitters: Vec<f64> = (0..pings.len())
                        .map(|i| {
                            if i == 0 {
                                0.0
                            } else {
                                (pings[i] - pings[i - 1]).abs()
                            }
                        })
                        .collect();
                    vec![
                        render_row_spans("P", &pings, colors.warn, true),
                        render_row_spans("J", &jitters, colors.accent, false),
                    ]
                };

                let mut row3 = vec![' '; inner_t.width as usize];
                let cursor_col = 2 + pad_left + sel_cell_idx;
                let readout = if self.trends_mode == TrendsMode::Latency {
                    format!("#{} {:.1}ms", sel.id, sel.ping_ms)
                } else {
                    to_ascii(&format!(
                        "#{} ↓{:.0} ↑{:.0}",
                        sel.id, sel.download_mbps, sel.upload_mbps
                    ))
                };
                let r_chars: Vec<char> = readout.chars().collect();
                let r_start = (inner_t.width as usize).saturating_sub(r_chars.len());
                if cursor_col < r_start {
                    row3[cursor_col] = if use_unicode() { '▲' } else { '^' };
                }
                let mut cursor_spans = Vec::new();
                if cursor_col < r_start {
                    cursor_spans.push(Span::raw(" ".repeat(cursor_col)));
                    cursor_spans.push(Span::styled(
                        row3[cursor_col].to_string(),
                        Style::default()
                            .fg(colors.accent)
                            .add_modifier(Modifier::BOLD),
                    ));
                    let gap = r_start.saturating_sub(cursor_col + 1);
                    cursor_spans.push(Span::raw(" ".repeat(gap)));
                } else {
                    cursor_spans.push(Span::raw(" ".repeat(r_start)));
                }
                cursor_spans.push(Span::styled(
                    format!("#{} ", sel.id),
                    Style::default().fg(colors.accent),
                ));
                if self.trends_mode == TrendsMode::Latency {
                    cursor_spans.push(Span::styled(
                        format!("{:.1}ms", sel.ping_ms),
                        Style::default().fg(colors.warn),
                    ));
                } else {
                    cursor_spans.push(Span::styled(
                        to_ascii(&format!("↓{:.0} ", sel.download_mbps)),
                        Style::default().fg(colors.down),
                    ));
                    cursor_spans.push(Span::styled(
                        to_ascii(&format!("↑{:.0}", sel.upload_mbps)),
                        Style::default().fg(colors.up),
                    ));
                }
                lines.push(Line::from(cursor_spans));
                f.render_widget(Paragraph::new(lines), inner_t);
            } else {
                f.render_widget(
                    Paragraph::new(Span::styled(
                        "No history yet",
                        Style::default().fg(colors.muted),
                    )),
                    inner_t,
                );
            }
        }
    }

    fn render_profile(
        &self,
        f: &mut Frame,
        area: Rect,
        st: &crate::engine::RunnerState,
        colors: &TuiColors,
        border_type: BorderType,
    ) {
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Fill(1),
                Constraint::Length(1),
                Constraint::Fill(1),
            ])
            .split(area);

        let disp_isp = if self.privacy {
            if st.asn.is_empty() {
                "░░░░░░░░░░░░".to_string()
            } else {
                "░░░░░░░░░░░░ (AS░░░░░)".to_string()
            }
        } else if !st.asn.is_empty() && !st.isp.contains(&st.asn) {
            format!("{} ({})", st.isp, st.asn)
        } else {
            st.isp.clone()
        };
        let disp_loc = if self.privacy {
            "░░░░░░░░░░░░"
        } else {
            &st.location
        };
        let disp_iface = if self.privacy {
            mask_iface(&st.iface_summary)
        } else {
            st.iface_summary.clone()
        };
        let disp_lan = if self.privacy {
            "░░░.░░░.░░░.░░░"
        } else {
            &st.lan_ip
        };
        let disp_vpn = if st.vpn_name.is_empty() {
            String::new()
        } else if self.privacy {
            "░░░".to_string()
        } else {
            st.vpn_name.clone()
        };

        let left_block = Block::default()
            .borders(Borders::ALL)
            .border_type(border_type)
            .padding(Padding::horizontal(1))
            .border_style(Style::default().fg(colors.white))
            .title(Span::styled(
                " CONNECTION PROFILE ",
                Style::default()
                    .fg(colors.white)
                    .add_modifier(Modifier::BOLD),
            ));
        let left_lines = vec![
            Line::from(vec![
                Span::styled("ISP      : ", Style::default().fg(colors.muted)),
                Span::styled(disp_isp, Style::default().fg(colors.white)),
            ]),
            Line::from(vec![
                Span::styled("Location : ", Style::default().fg(colors.muted)),
                Span::styled(disp_loc, Style::default().fg(colors.white)),
            ]),
            Line::from(vec![
                Span::styled("Interface: ", Style::default().fg(colors.muted)),
                Span::styled(
                    to_ascii(&format!("{disp_iface}  •  LAN: {disp_lan}")),
                    Style::default().fg(colors.accent),
                ),
            ]),
            Line::from(vec![
                Span::styled("VPN      : ", Style::default().fg(colors.muted)),
                Span::styled(disp_vpn, Style::default().fg(colors.accent)),
            ]),
        ];
        f.render_widget(Paragraph::new(left_lines).block(left_block), cols[0]);

        let disp_node = if self.privacy {
            "░░░ (░░░░░░░░░░)"
        } else {
            &st.colo_display
        };
        let disp_ip = if self.privacy {
            "░░░.░░░.░░░.░░░"
        } else {
            &st.ip
        };
        let right_block = Block::default()
            .borders(Borders::ALL)
            .border_type(border_type)
            .padding(Padding::horizontal(1))
            .border_style(Style::default().fg(colors.accent))
            .title(Span::styled(
                " EDGE & ROUTE ",
                Style::default()
                    .fg(colors.accent)
                    .add_modifier(Modifier::BOLD),
            ));
        let right_lines = vec![
            Line::from(vec![
                Span::styled("Node     : ", Style::default().fg(colors.muted)),
                Span::styled(
                    disp_node,
                    Style::default().fg(if self.privacy {
                        colors.warn
                    } else {
                        colors.accent
                    }),
                ),
            ]),
            Line::from(vec![
                Span::styled("Server   : ", Style::default().fg(colors.muted)),
                Span::styled(&st.edge_server, Style::default().fg(colors.white)),
            ]),
            Line::from(vec![
                Span::styled("Protocol : ", Style::default().fg(colors.muted)),
                Span::styled(
                    to_ascii(&format!("HTTP/1.1  •  {}", st.tls_version)),
                    Style::default().fg(colors.white),
                ),
            ]),
            Line::from(vec![
                Span::styled("Public IP: ", Style::default().fg(colors.muted)),
                Span::styled(
                    disp_ip,
                    Style::default().fg(if self.privacy {
                        colors.warn
                    } else {
                        colors.white
                    }),
                ),
            ]),
        ];
        f.render_widget(Paragraph::new(right_lines).block(right_block), cols[2]);
    }

    fn render_metrics(
        &self,
        f: &mut Frame,
        area: Rect,
        st: &crate::engine::RunnerState,
        colors: &TuiColors,
        border_type: BorderType,
    ) {
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Fill(1),
                Constraint::Length(1),
                Constraint::Fill(1),
                Constraint::Length(1),
                Constraint::Fill(1),
            ])
            .split(area);
        let preset = SIZE_PRESETS[self.size_idx];

        let cards = [
            (
                "LATENCY",
                &st.ping_val,
                "ms",
                colors.warn,
                st.phase == TestPhase::Ping,
            ),
            (
                &format!("DOWNLOAD ({} MB)", preset.down_bytes / 1_000_000),
                &st.down_val,
                "Mbps",
                colors.down,
                st.phase == TestPhase::Download,
            ),
            (
                &format!("UPLOAD ({} MB)", preset.up_bytes / 1_000_000),
                &st.up_val,
                "Mbps",
                colors.up,
                st.phase == TestPhase::Upload,
            ),
        ];

        for (idx, (title, val, unit, col, active)) in cards.iter().enumerate() {
            let title_txt = if *active {
                to_ascii(&format!(" ▸ {title} "))
            } else {
                format!(" {title} ")
            };
            let mut bstyle = Style::default().fg(*col);
            if *active {
                bstyle = bstyle.add_modifier(Modifier::BOLD);
            }
            let block = Block::default()
                .borders(Borders::ALL)
                .border_type(border_type)
                .border_style(bstyle)
                .title(Span::styled(title_txt, bstyle));
            let val_line = Line::from(vec![
                Span::styled(
                    (*val).as_str(),
                    Style::default().fg(*col).add_modifier(Modifier::BOLD),
                ),
                Span::styled(format!(" {unit}"), Style::default().fg(colors.muted)),
            ]);
            f.render_widget(
                Paragraph::new(val_line)
                    .alignment(Alignment::Center)
                    .block(block),
                cols[idx * 2],
            );
        }
    }

    fn render_progress(
        &self,
        f: &mut Frame,
        area: Rect,
        st: &crate::engine::RunnerState,
        colors: &TuiColors,
    ) {
        let thick_rows = if area.height >= 3 { 2 } else { 1 };
        let bar_w = area.width.saturating_sub(6) as usize;
        let bar_str = render_thick_bar(bar_w, st.progress);
        let pct = format!(" {:>3}%", (st.progress * 100.0) as i32);
        let bar_col = match st.phase {
            TestPhase::Ping => colors.warn,
            TestPhase::Download => colors.down,
            TestPhase::Upload => colors.up,
            TestPhase::Done => colors.down,
            TestPhase::Error => colors.warn,
            TestPhase::Idle => colors.muted,
        };
        for r in 0..thick_rows {
            let mut spans = vec![Span::styled(bar_str.clone(), Style::default().fg(bar_col))];
            if r + 1 == thick_rows {
                spans.push(Span::styled(
                    pct.clone(),
                    Style::default().fg(bar_col).add_modifier(Modifier::BOLD),
                ));
            }
            f.render_widget(
                Paragraph::new(Line::from(spans)),
                Rect::new(area.x, area.y + r, area.width, 1),
            );
        }

        let dot = if self.testing { "◉" } else { "●" };
        let status_line = Line::from(vec![
            Span::styled(
                to_ascii(&format!("{dot} ")),
                Style::default().fg(bar_col).add_modifier(Modifier::BOLD),
            ),
            Span::styled(&st.status, Style::default().fg(colors.white)),
        ]);
        f.render_widget(
            Paragraph::new(status_line),
            Rect::new(area.x, area.y + thick_rows, area.width, 1),
        );
    }

    fn render_history(
        &mut self,
        f: &mut Frame,
        area: Rect,
        colors: &TuiColors,
        border_type: BorderType,
    ) {
        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(border_type)
            .padding(Padding::horizontal(1))
            .border_style(Style::default().fg(colors.muted))
            .title(Span::styled(
                " TEST HISTORY ",
                Style::default()
                    .fg(colors.white)
                    .add_modifier(Modifier::BOLD),
            ));
        let inner = block.inner(area);
        f.render_widget(block, area);

        if inner.height < 3 {
            return;
        }

        let avg_d = if self.rows.is_empty() {
            0.0
        } else {
            self.rows.iter().map(|r| r.download_mbps).sum::<f64>() / self.rows.len() as f64
        };
        let avg_u = if self.rows.is_empty() {
            0.0
        } else {
            self.rows.iter().map(|r| r.upload_mbps).sum::<f64>() / self.rows.len() as f64
        };
        let peak_d = self
            .rows
            .iter()
            .map(|r| r.download_mbps)
            .fold(0.0_f64, f64::max);

        let stats = Line::from(vec![
            Span::styled(
                format!("Runs: {}", self.rows.len()),
                Style::default()
                    .fg(colors.white)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(to_ascii("  •  "), Style::default().fg(colors.muted)),
            Span::styled(
                to_ascii(&format!("Avg ↓: {avg_d:.2} Mbps")),
                Style::default()
                    .fg(colors.down)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(to_ascii("  •  "), Style::default().fg(colors.muted)),
            Span::styled(
                to_ascii(&format!("Avg ↑: {avg_u:.2} Mbps")),
                Style::default().fg(colors.up).add_modifier(Modifier::BOLD),
            ),
            Span::styled(to_ascii("  •  "), Style::default().fg(colors.muted)),
            Span::styled(
                to_ascii(&format!("Peak ↓: {peak_d:.2} Mbps")),
                Style::default().fg(colors.down),
            ),
        ]);
        f.render_widget(
            Paragraph::new(stats),
            Rect::new(inner.x, inner.y, inner.width, 1),
        );

        let hdr = format!(
            "{:>3}  {:<16}  {:>8}  {:>11}  {:>11}  {:>7}  {:<12}  {:<6}  {}",
            "#", "Date & Time", "Ping", "Down", "Up", "Size", "Interface", "VPN", "ISP & Location"
        );
        f.render_widget(
            Paragraph::new(Span::styled(
                hdr,
                Style::default()
                    .fg(colors.muted)
                    .add_modifier(Modifier::BOLD),
            )),
            Rect::new(inner.x, inner.y + 1, inner.width, 1),
        );

        let list_h = inner.height.saturating_sub(3) as usize;
        if self.selected_idx < self.scroll_offset {
            self.scroll_offset = self.selected_idx;
        } else if list_h > 0 && self.selected_idx >= self.scroll_offset + list_h {
            self.scroll_offset = self.selected_idx + 1 - list_h;
        }

        for (vis_idx, row) in self
            .rows
            .iter()
            .skip(self.scroll_offset)
            .take(list_h)
            .enumerate()
        {
            let actual_idx = self.scroll_offset + vis_idx;
            let selected = actual_idx == self.selected_idx;
            let (clean_iface, clean_vpn) = split_legacy_iface_vpn(&row.iface, &row.vpn);

            let disp_iface = if self.privacy {
                mask_iface(&clean_iface)
            } else {
                clean_iface
            };
            let disp_vpn = if clean_vpn.is_empty() {
                String::new()
            } else if self.privacy {
                "░░░".to_string()
            } else {
                clean_vpn
            };
            let disp_isp_loc = if self.privacy {
                "░░░░░░░░░░░░ (░░░░░░░░░░░░)".to_string()
            } else {
                format!("{} ({})", row.isp, row.location)
            };

            let row_rect = Rect::new(inner.x, inner.y + 2 + vis_idx as u16, inner.width, 1);
            if selected {
                let text = format!(
                    "{:>3}  {:<16}  {:>5.1} ms  {:>6.2} Mbps  {:>6.2} Mbps  {:>3.0}/{:<3.0}  {:<12}  {:<6}  {}",
                    row.id,
                    row.tested_at,
                    row.ping_ms,
                    row.download_mbps,
                    row.upload_mbps,
                    row.down_mb,
                    row.up_mb,
                    disp_iface.chars().take(12).collect::<String>(),
                    disp_vpn.chars().take(6).collect::<String>(),
                    disp_isp_loc
                );
                f.render_widget(
                    Paragraph::new(Span::styled(
                        text,
                        Style::default()
                            .fg(colors.select_fg)
                            .bg(colors.select_bg)
                            .add_modifier(Modifier::BOLD),
                    )),
                    row_rect,
                );
            } else {
                let line = Line::from(vec![
                    Span::styled(
                        format!("{:>3}  ", row.id),
                        Style::default().fg(colors.muted),
                    ),
                    Span::styled(
                        format!("{:<16}  ", row.tested_at),
                        Style::default().fg(colors.white),
                    ),
                    Span::styled(
                        format!("{:>5.1} ms  ", row.ping_ms),
                        Style::default().fg(colors.warn),
                    ),
                    Span::styled(
                        format!("{:>6.2} Mbps  ", row.download_mbps),
                        Style::default()
                            .fg(colors.down)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        format!("{:>6.2} Mbps  ", row.upload_mbps),
                        Style::default().fg(colors.up).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        format!("{:>3.0}/{:<3.0}  ", row.down_mb, row.up_mb),
                        Style::default().fg(colors.muted),
                    ),
                    Span::styled(
                        format!("{:<12}  ", disp_iface.chars().take(12).collect::<String>()),
                        Style::default().fg(colors.accent),
                    ),
                    Span::styled(
                        format!("{:<6}  ", disp_vpn.chars().take(6).collect::<String>()),
                        Style::default().fg(colors.accent),
                    ),
                    Span::styled(disp_isp_loc, Style::default().fg(colors.white)),
                ]);
                f.render_widget(Paragraph::new(line), row_rect);
            }
        }

        // Bottom preview bar inside history box
        if let Some(sel) = self.rows.get(self.selected_idx) {
            let (ci, cv) = split_legacy_iface_vpn(&sel.iface, &sel.vpn);
            let preview = if self.privacy {
                format!(
                    "Selected: ░░░░░░░░░░░░ • ░░░ (░░░░░░░░░░) • {}{}",
                    mask_iface(&ci),
                    if cv.is_empty() {
                        ""
                    } else {
                        " • VPN: ░░░"
                    }
                )
            } else {
                format!(
                    "Selected: {} • {} • {}{}",
                    sel.isp,
                    format_edge_node(&sel.edge, false),
                    ci,
                    if cv.is_empty() {
                        String::new()
                    } else {
                        format!(" • VPN: {cv}")
                    }
                )
            };
            f.render_widget(
                Paragraph::new(Span::styled(
                    to_ascii(&preview),
                    Style::default().fg(colors.muted),
                )),
                Rect::new(inner.x, inner.y + inner.height - 1, inner.width, 1),
            );
        }
    }

    fn render_footer(&self, f: &mut Frame, area: Rect, colors: &TuiColors) {
        let preset = SIZE_PRESETS[self.size_idx];
        let inner_w = area.width;
        let mut keys: Vec<(&str, String, ratatui::style::Color)> = if inner_w < 116 {
            vec![
                ("[R]", "Run".to_string(), colors.accent),
                (
                    "[S]",
                    format!("Size:{}", preset.label.replace(' ', "")),
                    colors.down,
                ),
                ("[Enter]", "Info".to_string(), colors.accent),
                (
                    "[P]",
                    if self.privacy { "Priv:ON" } else { "Privacy" }.to_string(),
                    if self.privacy {
                        colors.warn
                    } else {
                        colors.accent
                    },
                ),
                ("[D]", "Del".to_string(), colors.accent),
            ]
        } else {
            vec![
                ("[R]", "Run".to_string(), colors.accent),
                ("[S]", format!("Size: {}", preset.label), colors.down),
                ("[Enter]", "Details".to_string(), colors.accent),
                ("[↑/↓]", "Browse".to_string(), colors.accent),
                (
                    "[P]",
                    if self.privacy {
                        "Privacy: ON"
                    } else {
                        "Privacy"
                    }
                    .to_string(),
                    if self.privacy {
                        colors.warn
                    } else {
                        colors.accent
                    },
                ),
                ("[D]", "Delete".to_string(), colors.accent),
            ]
        };
        if inner_w >= 94 {
            keys.push((
                "[T]",
                if self.trends_mode == TrendsMode::Latency {
                    "Ping"
                } else {
                    "Trend"
                }
                .to_string(),
                if self.trends_mode == TrendsMode::Latency {
                    colors.warn
                } else {
                    colors.accent
                },
            ));
            keys.push(("[C]", "Theme".to_string(), colors.accent));
        }
        keys.push(("[Q]", "Quit".to_string(), colors.accent));

        let mut spans = Vec::new();
        for (cap, desc, col) in keys {
            spans.push(Span::styled(
                to_ascii(cap),
                Style::default().fg(col).add_modifier(Modifier::BOLD),
            ));
            spans.push(Span::raw(" "));
            let desc_style = if cap == "[P]" && self.privacy {
                Style::default()
                    .fg(colors.warn)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(colors.muted)
            };
            spans.push(Span::styled(desc, desc_style));
            spans.push(Span::raw("  "));
        }
        f.render_widget(Paragraph::new(Line::from(spans)), area);
    }

    fn render_detail_modal(
        &self,
        f: &mut Frame,
        area: Rect,
        colors: &TuiColors,
        border_type: BorderType,
    ) {
        let Some(row) = self.rows.get(self.selected_idx) else {
            return;
        };
        let w = 64u16.min(area.width.saturating_sub(4));
        let h = 16u16.min(area.height.saturating_sub(4));
        let rect = Rect::new((area.width - w) / 2, (area.height - h) / 2, w, h);
        f.render_widget(Clear, rect);

        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(border_type)
            .border_style(Style::default().fg(colors.accent))
            .title(Span::styled(
                format!(" RUN #{} DETAILS ", row.id),
                Style::default()
                    .fg(colors.accent)
                    .add_modifier(Modifier::BOLD),
            ));

        let (ci, cv) = split_legacy_iface_vpn(&row.iface, &row.vpn);
        let disp_isp = if self.privacy {
            "░░░░░░░░░░░░"
        } else {
            &row.isp
        };
        let disp_loc = if self.privacy {
            "░░░░░░░░░░░░"
        } else {
            &row.location
        };
        let disp_ip = if self.privacy {
            "░░░.░░░.░░░.░░░"
        } else if row.ip.is_empty() {
            "Unavailable"
        } else {
            &row.ip
        };
        let disp_iface = if self.privacy { mask_iface(&ci) } else { ci };
        let disp_vpn = if cv.is_empty() {
            String::new()
        } else if self.privacy {
            "░░░".to_string()
        } else {
            cv
        };
        let disp_edge = format_edge_node(&row.edge, self.privacy);

        let lines = vec![
            Line::from(format!("Tested At : {}", row.tested_at)),
            Line::from(vec![
                Span::styled("Latency   : ", Style::default().fg(colors.muted)),
                Span::styled(
                    format!("{:.1} ms", row.ping_ms),
                    Style::default()
                        .fg(colors.warn)
                        .add_modifier(Modifier::BOLD),
                ),
            ]),
            Line::from(vec![
                Span::styled("Download  : ", Style::default().fg(colors.muted)),
                Span::styled(
                    format!("{:.2} Mbps ({:.1} MB)", row.download_mbps, row.down_mb),
                    Style::default()
                        .fg(colors.down)
                        .add_modifier(Modifier::BOLD),
                ),
            ]),
            Line::from(vec![
                Span::styled("Upload    : ", Style::default().fg(colors.muted)),
                Span::styled(
                    format!("{:.2} Mbps ({:.1} MB)", row.upload_mbps, row.up_mb),
                    Style::default().fg(colors.up).add_modifier(Modifier::BOLD),
                ),
            ]),
            Line::from(format!("ISP       : {disp_isp}")),
            Line::from(format!("Location  : {disp_loc}")),
            Line::from(format!("Edge Node : {disp_edge}")),
            Line::from(format!("Interface : {disp_iface}")),
            Line::from(format!("VPN       : {disp_vpn}")),
            Line::from(format!("Public IP : {disp_ip}")),
            Line::from(""),
            Line::from(Span::styled(
                to_ascii("[←/↑] Prev  [→/↓] Next  [P] Privacy  [Esc/Enter] Close"),
                Style::default().fg(colors.muted),
            )),
        ];

        f.render_widget(Paragraph::new(lines).block(block), rect);
    }

    fn render_update_modal(
        &self,
        f: &mut Frame,
        area: Rect,
        colors: &TuiColors,
        border_type: BorderType,
    ) {
        let w = 68u16.min(area.width.saturating_sub(4));
        let h = 13u16.min(area.height.saturating_sub(4));
        let rect = Rect::new((area.width - w) / 2, (area.height - h) / 2, w, h);
        f.render_widget(Clear, rect);

        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(border_type)
            .border_style(Style::default().fg(colors.warn))
            .title(Span::styled(
                " BLIP UPDATE ",
                Style::default()
                    .fg(colors.warn)
                    .add_modifier(Modifier::BOLD),
            ));

        let channel = detect_install_channel();
        let cmd = upgrade_command(&channel);

        let mut lines = Vec::new();
        if let Some(ref info) = self.update_info {
            if info.update_available {
                lines.push(Line::from(Span::styled(
                    to_ascii(&format!(
                        "Update available: v{VERSION} → {}",
                        info.latest.as_deref().unwrap_or("")
                    )),
                    Style::default()
                        .fg(colors.warn)
                        .add_modifier(Modifier::BOLD),
                )));
            } else if let Some(ref latest) = info.latest {
                lines.push(Line::from(Span::styled(
                    format!("blip v{VERSION} is up to date (latest {latest})"),
                    Style::default()
                        .fg(colors.down)
                        .add_modifier(Modifier::BOLD),
                )));
            } else {
                lines.push(Line::from(Span::styled(
                    "Update check unavailable right now.",
                    Style::default().fg(colors.warn),
                )));
            }
        } else {
            lines.push(Line::from("Checking for updates..."));
        }

        lines.push(Line::from(format!("Channel : {}", channel_label(&channel))));
        lines.push(Line::from(format!("Upgrade : {cmd}")));
        if let Some((ref msg, _)) = self.clipboard_msg {
            lines.push(Line::from(Span::styled(
                msg.as_str(),
                Style::default().fg(colors.down),
            )));
        } else {
            lines.push(Line::from(""));
        }
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "[C] Copy command  [R] Remind next launch  [Esc] Close",
            Style::default().fg(colors.muted),
        )));

        f.render_widget(Paragraph::new(lines).block(block), rect);
    }
}

pub fn run_tui(
    db_path: PathBuf,
    size_idx: usize,
    privacy: bool,
    no_color: bool,
    theme: String,
    check_updates: bool,
) -> io::Result<i32> {
    let mut app = BlipTuiApp::new(db_path, size_idx, privacy, no_color, theme, check_updates)
        .map_err(|e| io::Error::other(e.to_string()))?;

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let res = (|| -> io::Result<()> {
        loop {
            let size = terminal.size()?;
            app.poll_background(size.width, size.height);
            terminal.draw(|f| app.render(f))?;

            if event::poll(Duration::from_millis(80))? {
                if let Event::Key(key) = event::read()? {
                    if key.kind == KeyEventKind::Press && app.handle_key(key.code) {
                        break;
                    }
                }
            }
            app.tick = app.tick.wrapping_add(1);
        }
        Ok(())
    })();

    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;

    res?;
    Ok(0)
}
