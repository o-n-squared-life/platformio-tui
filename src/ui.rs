use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    symbols::border,
    text::{Line, Span},
    widgets::{
        Block, Borders, Clear, List, ListItem, Padding, Paragraph, Row, Scrollbar,
        ScrollbarOrientation, ScrollbarState, Table, Tabs,
    },
};

use crate::app::{App, InputMode, LibraryView, Popup, Tab, UploadMonitorPhase};

// ── Color palette ───────────────────────────────────────

const ACCENT: Color = Color::Rgb(97, 175, 239);    // soft blue
const ACCENT2: Color = Color::Rgb(198, 120, 221);   // purple (secondary accent)
const SUCCESS: Color = Color::Rgb(152, 195, 121);   // muted green
const ERROR: Color = Color::Rgb(224, 108, 117);     // soft red
const WARN: Color = Color::Rgb(229, 192, 123);      // warm yellow
const DIM: Color = Color::Rgb(92, 99, 112);         // muted gray
const FG: Color = Color::Rgb(171, 178, 191);        // main text
const FG_BRIGHT: Color = Color::Rgb(220, 223, 228); // bright text
const SURFACE: Color = Color::Rgb(40, 44, 52);      // card background
const SURFACE_HL: Color = Color::Rgb(50, 56, 66);   // highlighted row
const BAR_BG: Color = Color::Rgb(33, 37, 43);       // status bar background
const TAB_ACTIVE_BG: Color = Color::Rgb(50, 56, 66);

// Tab icons
const TAB_ICONS: &[&str] = &["PRJ", "OUT", "LIB", "DEV", "SER"];

// ── Rounded block helper ────────────────────────────────

fn panel(title: &str) -> Block<'_> {
    Block::default()
        .borders(Borders::ALL)
        .border_set(border::ROUNDED)
        .border_style(Style::default().fg(DIM))
        .title(format!(" {title} "))
        .title_style(Style::default().fg(ACCENT).add_modifier(Modifier::BOLD))
        .padding(Padding::horizontal(1))
}

fn section_header(title: &str) -> Block<'_> {
    Block::default()
        .borders(Borders::TOP)
        .border_set(border::Set {
            top_left: "├",
            top_right: "┤",
            ..border::ROUNDED
        })
        .border_style(Style::default().fg(DIM))
        .title(format!(" {title} "))
        .title_style(Style::default().fg(ACCENT2))
}

// ── Key badge helper ────────────────────────────────────

fn key_badge<'a>(key: &'a str, desc: &'a str) -> Vec<Span<'a>> {
    vec![
        Span::styled(" ", Style::default()),
        Span::styled(key, Style::default().fg(BAR_BG).bg(ACCENT).add_modifier(Modifier::BOLD)),
        Span::styled(format!(" {desc}"), Style::default().fg(DIM)),
    ]
}

// ── Main render ─────────────────────────────────────────

pub fn render(frame: &mut Frame, app: &App) {
    // Clear with dark background
    let bg = Block::default().style(Style::default().bg(Color::Rgb(30, 33, 39)));
    frame.render_widget(bg, frame.area());

    let [tabs_area, content_area, status_area, keybinds_area] = Layout::vertical([
        Constraint::Length(3),
        Constraint::Min(1),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(frame.area());

    render_tabs(frame, app, tabs_area);

    match app.tab {
        Tab::Project => render_project(frame, app, content_area),
        Tab::Output => render_output(frame, app, content_area),
        Tab::Library => render_library(frame, app, content_area),
        Tab::Devices => render_devices(frame, app, content_area),
        Tab::Serial => render_serial(frame, app, content_area),
    }

    render_status(frame, app, status_area);
    render_keybinds(frame, app, keybinds_area);

    // Popup overlay (rendered last, on top)
    if let Some(popup) = &app.popup {
        match popup {
            Popup::PortPicker | Popup::PortPickerUploadMonitor => render_port_picker(frame, app),
        }
    }
}

// ── Tabs bar ────────────────────────────────────────────

fn render_tabs(frame: &mut Frame, app: &App, area: Rect) {
    let titles: Vec<Line> = Tab::ALL
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let icon = TAB_ICONS.get(i).unwrap_or(&"");
            let num = format!("{}", i + 1);
            if app.tab == *t {
                Line::from(vec![
                    Span::styled(format!("{icon} "), Style::default().fg(ACCENT)),
                    Span::styled(num.clone(), Style::default().fg(ACCENT).add_modifier(Modifier::DIM)),
                    Span::styled(":", Style::default().fg(DIM)),
                    Span::styled(t.label(), Style::default().fg(FG_BRIGHT).add_modifier(Modifier::BOLD)),
                ])
            } else {
                Line::from(vec![
                    Span::styled(format!("{icon} "), Style::default().fg(DIM)),
                    Span::styled(num.clone(), Style::default().fg(DIM)),
                    Span::styled(":", Style::default().fg(DIM)),
                    Span::styled(t.label(), Style::default().fg(DIM)),
                ])
            }
        })
        .collect();

    let tabs = Tabs::new(titles)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_set(border::ROUNDED)
                .border_style(Style::default().fg(DIM))
                .title(" pio-tui ")
                .title_style(Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)),
        )
        .select(app.tab.index())
        .highlight_style(Style::default().bg(TAB_ACTIVE_BG))
        .divider(Span::styled(" │ ", Style::default().fg(DIM)));

    frame.render_widget(tabs, area);
}

// ── Project tab ─────────────────────────────────────────

fn render_project(frame: &mut Frame, app: &App, area: Rect) {
    let block = panel("Project");

    if !app.has_project {
        let msg = Paragraph::new(vec![
            Line::from(""),
            Line::from(vec![
                Span::styled("  ! ", Style::default().fg(WARN)),
                Span::styled(
                    "No platformio.ini found.",
                    Style::default().fg(FG_BRIGHT),
                ),
            ]),
            Line::from(""),
            Line::from(Span::styled(
                "    Pass a project directory as argument or cd into one.",
                Style::default().fg(DIM),
            )),
        ])
        .block(block);
        frame.render_widget(msg, area);
        return;
    }

    let inner = block.inner(area);
    frame.render_widget(block, area);

    let [info_area, env_area, actions_area] = Layout::vertical([
        Constraint::Length(2),
        Constraint::Min(3),
        Constraint::Length(3),
    ])
    .areas(inner);

    // Project path with styled icon
    let dir_name = app
        .project_dir
        .file_name()
        .and_then(|f| f.to_str())
        .unwrap_or(".");
    let full_path = format!("{}", app.project_dir.display());

    let info = Paragraph::new(Line::from(vec![
        Span::styled(":: ", Style::default().fg(DIM)),
        Span::styled(dir_name, Style::default().fg(FG_BRIGHT).add_modifier(Modifier::BOLD)),
        Span::styled(
            format!("  {full_path}"),
            Style::default().fg(DIM).add_modifier(Modifier::ITALIC),
        ),
    ]));
    frame.render_widget(info, info_area);

    // Environments list

    let env_count = app.environments.len();
    let items: Vec<ListItem> = app
        .environments
        .iter()
        .enumerate()
        .map(|(i, env)| {
            let selected = i == app.selected_env;
            let marker = if selected { "▸ " } else { "  " };
            let board = env.board.as_deref().unwrap_or("?");
            let platform = env.platform.as_deref().unwrap_or("?");
            let framework = env.framework.as_deref().unwrap_or("");

            let mut spans = vec![
                Span::styled(
                    marker,
                    Style::default().fg(if selected { ACCENT } else { DIM }),
                ),
                Span::styled(
                    &env.name,
                    Style::default()
                        .fg(if selected { FG_BRIGHT } else { FG })
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!("  ◈ {board}"),
                    Style::default().fg(if selected { ACCENT } else { DIM }),
                ),
                Span::styled(
                    format!("  ⊡ {platform}"),
                    Style::default().fg(if selected { ACCENT2 } else { DIM }),
                ),
            ];
            if !framework.is_empty() {
                spans.push(Span::styled(
                    format!("  fw: {framework}"),
                    Style::default().fg(DIM),
                ));
            }

            let line = Line::from(spans);
            let style = if selected {
                Style::default().bg(SURFACE_HL)
            } else {
                Style::default()
            };
            ListItem::new(line).style(style)
        })
        .collect();

    let env_title = if env_count > 0 {
        format!("Environments ({env_count})")
    } else {
        "Environments".into()
    };
    let env_list = List::new(items).block(
        section_header(&env_title),
    );
    frame.render_widget(env_list, env_area);

    // Action hints — styled badges
    let mut action_spans = Vec::new();
    action_spans.push(Span::styled("  ", Style::default()));
    action_spans.extend(key_badge("b", "Build"));
    action_spans.extend(key_badge("u", "Upload"));
    action_spans.extend(key_badge("x", "Clean"));
    action_spans.extend(key_badge("m", "Monitor"));

    let actions = Paragraph::new(Line::from(action_spans)).block(
        Block::default()
            .borders(Borders::TOP)
            .border_set(border::Set {
                top_left: "├",
                top_right: "┤",
                ..border::ROUNDED
            })
            .border_style(Style::default().fg(DIM)),
    );
    frame.render_widget(actions, actions_area);
}

// ── Output tab ──────────────────────────────────────────

fn render_output(frame: &mut Frame, app: &App, area: Rect) {
    let (title, title_style) = if app.command_running {
        let spinner = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
        let idx = (app.frame as usize / 2) % spinner.len();
        (
            format!(" {} {} ", spinner[idx], app.last_command),
            Style::default().fg(WARN).add_modifier(Modifier::BOLD),
        )
    } else if let Some(ok) = app.last_success {
        let (icon, color) = if ok { ("✓", SUCCESS) } else { ("✗", ERROR) };
        (
            format!(" {icon} {} ", app.last_command),
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        )
    } else {
        (
            " Output ".to_string(),
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        )
    };

    let block = Block::default()
        .borders(Borders::ALL)
        .border_set(border::ROUNDED)
        .border_style(Style::default().fg(DIM))
        .title(title)
        .title_style(title_style)
        .padding(Padding::horizontal(1));

    if app.output_lines.is_empty() {
        let msg = Paragraph::new(vec![
            Line::from(""),
            Line::from(vec![
                Span::styled("  ", Style::default()),
                Span::styled(
                    "No output yet. Run a command from the Project tab.",
                    Style::default().fg(DIM),
                ),
            ]),
        ])
        .block(block);
        frame.render_widget(msg, area);
        return;
    }

    let inner_rect = block.inner(area);
    let inner_height = inner_rect.height as usize;
    let total = app.output_lines.len();
    let start = if total > inner_height {
        app.output_scroll.min(total - inner_height)
    } else {
        0
    };

    // Line number gutter width
    let gutter_width = format!("{}", total).len();

    let lines: Vec<Line> = app.output_lines[start..]
        .iter()
        .take(inner_height)
        .enumerate()
        .map(|(i, l)| {
            let line_num = start + i + 1;
            let gutter = format!("{:>w$} │ ", line_num, w = gutter_width);

            let color = if l.contains("ERROR") || l.contains("error") || l.contains("FAILED") {
                ERROR
            } else if l.contains("WARNING") || l.contains("warning") {
                WARN
            } else if l.contains("SUCCESS") || l.starts_with("══") {
                SUCCESS
            } else if l.starts_with("──") || l.starts_with("Processing") {
                ACCENT
            } else {
                FG
            };

            Line::from(vec![
                Span::styled(gutter, Style::default().fg(DIM)),
                Span::styled(l.as_str(), Style::default().fg(color)),
            ])
        })
        .collect();

    // Scroll position indicator
    let visible_end = (start + inner_height).min(total);
    let pct = if total > 0 {
        (visible_end * 100) / total
    } else {
        100
    };
    let scroll_info = format!(" {visible_end}/{total} ({pct}%) ");

    let output = Paragraph::new(lines).block(
        block.title_bottom(
            Line::from(Span::styled(
                scroll_info,
                Style::default().fg(DIM),
            ))
            .right_aligned(),
        ),
    );
    frame.render_widget(output, area);

    // Scrollbar
    if total > inner_height {
        let mut scrollbar_state = ScrollbarState::new(total.saturating_sub(inner_height))
            .position(start);
        let scrollbar = Scrollbar::new(ScrollbarOrientation::VerticalRight)
            .begin_symbol(Some("↑"))
            .end_symbol(Some("↓"))
            .track_symbol(Some("│"))
            .thumb_symbol("█")
            .style(Style::default().fg(DIM));

        frame.render_stateful_widget(
            scrollbar,
            inner_rect,
            &mut scrollbar_state,
        );
    }
}

// ── Library tab ─────────────────────────────────────────

fn render_library(frame: &mut Frame, app: &App, area: Rect) {
    let view_label = match app.lib_view {
        LibraryView::Search => "Search",
        LibraryView::Installed => "Installed",
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_set(border::ROUNDED)
        .border_style(Style::default().fg(DIM))
        .title(" Libraries ".to_string())
        .title_style(Style::default().fg(ACCENT).add_modifier(Modifier::BOLD))
        .title_bottom(
            Line::from(Span::styled(
                format!(" {view_label} "),
                Style::default().fg(ACCENT2),
            ))
            .right_aligned(),
        )
        .padding(Padding::horizontal(1));

    let inner = block.inner(area);
    frame.render_widget(block, area);

    match app.lib_view {
        LibraryView::Search => render_lib_search(frame, app, inner),
        LibraryView::Installed => render_lib_installed(frame, app, inner),
    }
}

fn render_lib_search(frame: &mut Frame, app: &App, area: Rect) {
    let [search_area, results_area] =
        Layout::vertical([Constraint::Length(3), Constraint::Min(1)]).areas(area);

    // Search bar
    let active = app.input_mode == InputMode::Search;
    let border_color = if active { ACCENT } else { DIM };
    let cursor = if active { "│" } else { "" };

    let search_text = format!(" > {}{cursor}", app.search_query);
    let search = Paragraph::new(search_text)
        .style(Style::default().fg(if active { FG_BRIGHT } else { DIM }))
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_set(border::ROUNDED)
                .border_style(Style::default().fg(border_color))
                .title(if active { " Search (active) " } else { " Search " })
                .title_style(Style::default().fg(border_color)),
        );
    frame.render_widget(search, search_area);

    // Results
    if app.search_loading {
        let spinner = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
        let spin = spinner[(app.frame as usize / 2) % spinner.len()];
        let p = Paragraph::new(vec![
            Line::from(""),
            Line::from(vec![
                Span::styled(format!("  {spin} "), Style::default().fg(WARN)),
                Span::styled(
                    "Searching the PlatformIO registry...",
                    Style::default().fg(DIM),
                ),
            ]),
        ]);
        frame.render_widget(p, results_area);
        return;
    }

    if app.search_results.is_empty() {
        let msg = if app.search_query.is_empty() {
            vec![
                Line::from(""),
                Line::from(vec![
                    Span::styled("  Press ", Style::default().fg(DIM)),
                    Span::styled("/", Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)),
                    Span::styled(" to search for packages", Style::default().fg(DIM)),
                ]),
            ]
        } else if app.input_mode == InputMode::Search {
            vec![
                Line::from(""),
                Line::from(vec![
                    Span::styled("  Press ", Style::default().fg(DIM)),
                    Span::styled("Enter", Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)),
                    Span::styled(" to search", Style::default().fg(DIM)),
                ]),
            ]
        } else {
            vec![
                Line::from(""),
                Line::from(Span::styled(
                    "  No results found",
                    Style::default().fg(DIM),
                )),
            ]
        };
        let p = Paragraph::new(msg);
        frame.render_widget(p, results_area);
        return;
    }

    let items: Vec<ListItem> = app
        .search_results
        .iter()
        .enumerate()
        .map(|(i, pkg)| {
            let selected = i == app.lib_selected;
            let marker = if selected { "▸ " } else { "  " };
            let line = Line::from(vec![
                Span::styled(
                    marker,
                    Style::default().fg(if selected { ACCENT } else { DIM }),
                ),
                Span::styled(
                    &pkg.name,
                    Style::default()
                        .fg(if selected { FG_BRIGHT } else { FG })
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!("  v{}", pkg.version),
                    Style::default().fg(ACCENT2),
                ),
            ]);
            let style = if selected {
                Style::default().bg(SURFACE_HL)
            } else {
                Style::default()
            };
            ListItem::new(line).style(style)
        })
        .collect();

    let result_count = app.search_results.len();
    let title = format!("Results ({result_count})");
    let list = List::new(items).block(section_header(&title));
    frame.render_widget(list, results_area);
}

fn render_lib_installed(frame: &mut Frame, app: &App, area: Rect) {
    if app.installed_pkgs.is_empty() {
        let p = if app.lib_loading {
            let spinner = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
            let spin = spinner[(app.frame as usize / 2) % spinner.len()];
            Paragraph::new(vec![
                Line::from(""),
                Line::from(vec![
                    Span::styled(format!("  {spin} "), Style::default().fg(WARN)),
                    Span::styled(
                        "Reading installed packages...",
                        Style::default().fg(DIM),
                    ),
                ]),
            ])
        } else {
            Paragraph::new(vec![
                Line::from(""),
                Line::from(vec![
                    Span::styled("  Press ", Style::default().fg(DIM)),
                    Span::styled("r", Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)),
                    Span::styled(" to refresh package list", Style::default().fg(DIM)),
                ]),
            ])
        };
        frame.render_widget(p, area);
        return;
    }

    let items: Vec<ListItem> = app
        .installed_pkgs
        .iter()
        .enumerate()
        .map(|(i, pkg)| {
            let selected = i == app.lib_selected;
            let marker = if selected { "▸ " } else { "  " };
            let line = Line::from(vec![
                Span::styled(
                    marker,
                    Style::default().fg(if selected { ACCENT } else { DIM }),
                ),
                Span::styled(
                    "- ",
                    Style::default().fg(DIM),
                ),
                Span::styled(
                    &pkg.name,
                    Style::default()
                        .fg(if selected { FG_BRIGHT } else { FG })
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!("  v{}", pkg.version),
                    Style::default().fg(if selected { ACCENT2 } else { DIM }),
                ),
            ]);
            let style = if selected {
                Style::default().bg(SURFACE_HL)
            } else {
                Style::default()
            };
            ListItem::new(line).style(style)
        })
        .collect();

    let pkg_count = app.installed_pkgs.len();
    let title = format!("Installed ({pkg_count})");
    let list = List::new(items).block(section_header(&title));
    frame.render_widget(list, area);
}

// ── Devices tab ─────────────────────────────────────────

fn render_devices(frame: &mut Frame, app: &App, area: Rect) {
    let spinner = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
    let spin = spinner[(app.frame as usize / 2) % spinner.len()];

    let block = if app.devices_loading {
        Block::default()
            .borders(Borders::ALL)
            .border_set(border::ROUNDED)
            .border_style(Style::default().fg(DIM))
            .title(format!(" {spin} Scanning devices... "))
            .title_style(Style::default().fg(WARN))
            .padding(Padding::horizontal(1))
    } else {
        panel("Devices")
    };

    if app.devices.is_empty() {
        let msg = if app.devices_loading {
            Paragraph::new(vec![
                Line::from(""),
                Line::from(Span::styled(
                    "  Asking PlatformIO for connected boards...",
                    Style::default().fg(DIM),
                )),
            ])
        } else {
            Paragraph::new(vec![
                Line::from(""),
                Line::from(vec![
                    Span::styled("  ", Style::default()),
                    Span::styled("No devices found. Press ", Style::default().fg(DIM)),
                    Span::styled("r", Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)),
                    Span::styled(" to refresh.", Style::default().fg(DIM)),
                ]),
            ])
        };
        frame.render_widget(msg.block(block), area);
        return;
    }

    let header = Row::new(vec!["", "Port", "Description", "HWID"])
        .style(
            Style::default()
                .fg(ACCENT)
                .add_modifier(Modifier::BOLD),
        )
        .bottom_margin(1);

    let rows: Vec<Row> = app
        .devices
        .iter()
        .enumerate()
        .map(|(i, dev)| {
            let selected = i == app.device_selected;
            let marker = if selected { "▸" } else { " " };
            let style = if selected {
                Style::default().bg(SURFACE_HL).fg(FG_BRIGHT)
            } else if i % 2 == 0 {
                Style::default().fg(FG)
            } else {
                Style::default().bg(SURFACE).fg(FG)
            };
            Row::new(vec![
                marker.to_string(),
                dev.port.clone(),
                dev.description.clone(),
                dev.hwid.clone(),
            ])
            .style(style)
        })
        .collect();

    let device_count = app.devices.len();
    let table = Table::new(
        rows,
        [
            Constraint::Length(2),
            Constraint::Length(20),
            Constraint::Min(30),
            Constraint::Min(30),
        ],
    )
    .header(header)
    .block(
        Block::default()
            .borders(Borders::ALL)
            .border_set(border::ROUNDED)
            .border_style(Style::default().fg(DIM))
            .title(format!(" Devices ({device_count}) "))
            .title_style(Style::default().fg(ACCENT).add_modifier(Modifier::BOLD))
            .padding(Padding::horizontal(1)),
    );

    frame.render_widget(table, area);
}

// ── Serial tab ──────────────────────────────────────────

fn render_serial(frame: &mut Frame, app: &App, area: Rect) {
    // Dedicated upload+monitor split view
    if app.upload_monitor.is_some() {
        render_upload_monitor(frame, app, area);
        return;
    }

    let (status, status_color) = if app.serial_active {
        ("● Connected", SUCCESS)
    } else {
        ("○ Disconnected", DIM)
    };

    let block = Block::default()
        .borders(Borders::ALL)
        .border_set(border::ROUNDED)
        .border_style(Style::default().fg(if app.serial_active { SUCCESS } else { DIM }))
        .title(" Serial Monitor ")
        .title_style(Style::default().fg(ACCENT).add_modifier(Modifier::BOLD))
        .title_bottom(
            Line::from(Span::styled(status, Style::default().fg(status_color)))
                .right_aligned(),
        )
        .padding(Padding::horizontal(1));

    let inner = block.inner(area);
    frame.render_widget(block, area);

    if !app.serial_active && app.serial_lines.is_empty() {
        let msg = Paragraph::new(vec![
            Line::from(""),
            Line::from(vec![
                Span::styled("  Press ", Style::default().fg(DIM)),
                Span::styled(
                    "m",
                    Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    " to start serial monitor.",
                    Style::default().fg(DIM),
                ),
            ]),
        ]);
        frame.render_widget(msg, inner);
        return;
    }

    let [output_area, input_area] =
        Layout::vertical([Constraint::Min(1), Constraint::Length(3)]).areas(inner);

    // Serial output with line numbers
    let inner_height = output_area.height as usize;
    let total = app.serial_lines.len();
    let start = if total > inner_height {
        app.serial_scroll.min(total - inner_height)
    } else {
        0
    };

    let gutter_width = format!("{}", total.max(1)).len();

    let lines: Vec<Line> = app.serial_lines[start..]
        .iter()
        .take(inner_height)
        .enumerate()
        .map(|(i, l)| {
            let line_num = start + i + 1;
            let gutter = format!("{:>w$} │ ", line_num, w = gutter_width);
            Line::from(vec![
                Span::styled(gutter, Style::default().fg(DIM)),
                Span::raw(l.as_str()),
            ])
        })
        .collect();

    let output = Paragraph::new(lines);
    frame.render_widget(output, output_area);

    // Serial input box
    let input_active = app.input_mode == InputMode::SerialInput;
    let input_border = if input_active { ACCENT } else { DIM };
    let cursor = if input_active { "│" } else { "" };
    let input_text = format!(" > {}{cursor}", app.serial_input);

    let input = Paragraph::new(input_text)
        .style(Style::default().fg(if input_active { FG_BRIGHT } else { DIM }))
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_set(border::ROUNDED)
                .border_style(Style::default().fg(input_border))
                .title(if input_active {
                    " Input (active) "
                } else {
                    " Input "
                })
                .title_style(Style::default().fg(input_border)),
        );
    frame.render_widget(input, input_area);
}

// ── Upload & Monitor split view ─────────────────────────

fn render_upload_monitor(frame: &mut Frame, app: &App, area: Rect) {
    let phase = app.upload_monitor.unwrap_or(UploadMonitorPhase::Uploading);
    let env = app
        .environments
        .get(app.selected_env)
        .map(|e| e.name.as_str())
        .unwrap_or("?");
    let port = app.upload_monitor_port.as_deref().unwrap_or("auto");

    // ── Pipeline indicator header ───────────────────────
    let [header_area, body_area] =
        Layout::vertical([Constraint::Length(3), Constraint::Min(3)]).areas(area);

    let upload_done = phase == UploadMonitorPhase::Monitoring;

    // Step 1: Upload
    let (up_mark, up_color) = if upload_done {
        ("[OK]", SUCCESS)
    } else {
        ("[..]", WARN)
    };
    // Step 2: Monitor
    let (mon_mark, mon_color) = if upload_done {
        ("[ON]", SUCCESS)
    } else {
        ("[--]", DIM)
    };

    let pipeline_title = Line::from(vec![
        Span::styled(" Upload & Monitor  ", Style::default().fg(ACCENT2).add_modifier(Modifier::BOLD)),
        Span::styled(up_mark, Style::default().fg(up_color).add_modifier(Modifier::BOLD)),
        Span::styled(" Upload ", Style::default().fg(if upload_done { SUCCESS } else { WARN })),
        Span::styled("→ ", Style::default().fg(DIM)),
        Span::styled(mon_mark, Style::default().fg(mon_color).add_modifier(Modifier::BOLD)),
        Span::styled(" Monitor ", Style::default().fg(if upload_done { SUCCESS } else { DIM })),
    ]);

    let header_block = Block::default()
        .borders(Borders::ALL)
        .border_set(border::ROUNDED)
        .border_style(Style::default().fg(DIM))
        .title(pipeline_title)
        .title_style(Style::default().fg(ACCENT2).add_modifier(Modifier::BOLD))
        .title_bottom(
            Line::from(Span::styled(
                format!(" {env} @ {port} "),
                Style::default().fg(DIM),
            ))
            .right_aligned(),
        )
        .padding(Padding::horizontal(1));

    let header_inner = header_block.inner(header_area);
    frame.render_widget(header_block, header_area);

    let header_note = if upload_done {
        Line::from(Span::styled(
            "  Upload complete. Serial monitor is live.",
            Style::default().fg(SUCCESS),
        ))
    } else {
        Line::from(vec![
            Span::styled("  Uploading firmware", Style::default().fg(WARN)),
            Span::styled(
                " — monitor will open automatically on success.",
                Style::default().fg(DIM),
            ),
        ])
    };
    frame.render_widget(Paragraph::new(header_note), header_inner);

    // ── Body: upload log (top) + serial output (bottom) ─
    let [upload_area, serial_area] =
        Layout::vertical([Constraint::Percentage(40), Constraint::Percentage(60)])
            .areas(body_area);

    // Upload log pane
    let upload_block = Block::default()
        .borders(Borders::ALL)
        .border_set(border::ROUNDED)
        .border_style(Style::default().fg(if upload_done { SUCCESS } else { WARN }))
        .title(" Build / Upload Log ")
        .title_style(Style::default().fg(if upload_done { SUCCESS } else { WARN }))
        .padding(Padding::horizontal(1));
    let upload_inner = upload_block.inner(upload_area);
    frame.render_widget(upload_block, upload_area);
    render_log_pane(
        frame,
        &app.upload_output_lines,
        app.upload_output_scroll,
        upload_inner,
    );

    // Serial output pane
    let serial_title = if upload_done {
        " Serial Monitor - live "
    } else {
        " Serial Monitor - waiting for upload "
    };
    let serial_block = Block::default()
        .borders(Borders::ALL)
        .border_set(border::ROUNDED)
        .border_style(Style::default().fg(if upload_done { SUCCESS } else { DIM }))
        .title(serial_title)
        .title_style(Style::default().fg(if upload_done { SUCCESS } else { DIM }))
        .padding(Padding::horizontal(1));
    let serial_inner = serial_block.inner(serial_area);
    frame.render_widget(serial_block, serial_area);

    if upload_done && !app.serial_lines.is_empty() {
        render_log_pane(
            frame,
            &app.serial_lines,
            app.serial_scroll,
            serial_inner,
        );
    } else {
        let msg = Paragraph::new(Line::from(Span::styled(
            "  Waiting...",
            Style::default().fg(DIM),
        )));
        frame.render_widget(msg, serial_inner);
    }
}

/// Render a scrollable, line-numbered log pane.
fn render_log_pane(frame: &mut Frame, lines: &[String], scroll: usize, area: Rect) {
    if lines.is_empty() {
        return;
    }
    let height = area.height as usize;
    let total = lines.len();
    let start = if total > height {
        scroll.min(total - height)
    } else {
        0
    };
    let gutter_width = format!("{}", total.max(1)).len();

    let rendered: Vec<Line> = lines[start..]
        .iter()
        .take(height)
        .enumerate()
        .map(|(i, l)| {
            let line_num = start + i + 1;
            let gutter = format!("{:>w$} │ ", line_num, w = gutter_width);
            let color = if l.contains("ERROR") || l.contains("FAILED") || l.contains("error") {
                ERROR
            } else if l.contains("WARNING") || l.contains("warning") {
                WARN
            } else if l.contains("SUCCESS") || l.contains("Writing") || l.contains("Hash of data") {
                SUCCESS
            } else {
                FG
            };
            Line::from(vec![
                Span::styled(gutter, Style::default().fg(DIM)),
                Span::styled(l.as_str(), Style::default().fg(color)),
            ])
        })
        .collect();

    frame.render_widget(Paragraph::new(rendered), area);

    if total > height {
        let mut sb = ScrollbarState::new(total.saturating_sub(height)).position(start);
        frame.render_stateful_widget(
            Scrollbar::new(ScrollbarOrientation::VerticalRight)
                .begin_symbol(Some("↑"))
                .end_symbol(Some("↓"))
                .track_symbol(Some("│"))
                .thumb_symbol("█")
                .style(Style::default().fg(DIM)),
            area,
            &mut sb,
        );
    }
}

// ── Status bar ──────────────────────────────────────────

fn render_status(frame: &mut Frame, app: &App, area: Rect) {
    let text = app.status_text();

    let (_icon_color, text_color) = if app.command_running {
        (WARN, WARN)
    } else if app.serial_active {
        (SUCCESS, SUCCESS)
    } else if app.last_success == Some(false) {
        (ERROR, ERROR)
    } else if app.last_success == Some(true) {
        (SUCCESS, FG)
    } else {
        (ACCENT, FG)
    };

    let status = Paragraph::new(Line::from(vec![
        Span::styled(" ", Style::default().bg(BAR_BG)),
        Span::styled(&text, Style::default().fg(text_color).bg(BAR_BG)),
    ]))
    .style(Style::default().bg(BAR_BG));

    frame.render_widget(status, area);
}

// ── Keybinds bar ────────────────────────────────────────

fn render_keybinds(frame: &mut Frame, app: &App, area: Rect) {
    let spans = match app.input_mode {
        InputMode::Search => {
            let mut s = Vec::new();
            s.push(Span::styled(" ", Style::default()));
            s.extend(key_badge("Type", "search"));
            s.extend(key_badge("⏎", "submit"));
            s.extend(key_badge("Esc", "cancel"));
            s
        }
        InputMode::SerialInput => {
            let mut s = Vec::new();
            s.push(Span::styled(" ", Style::default()));
            s.extend(key_badge("Type", "send"));
            s.extend(key_badge("⏎", "send"));
            s.extend(key_badge("Esc", "back"));
            s
        }
        InputMode::Normal => {
            let mut s = Vec::new();
            s.push(Span::styled(" ", Style::default()));
            match app.tab {
                Tab::Project => {
                    s.extend(key_badge("b", "Build"));
                    s.extend(key_badge("u", "Upload"));
                    s.extend(key_badge("U", "Upload+Mon"));
                    s.extend(key_badge("x", "Clean"));
                    s.extend(key_badge("m", "Monitor"));
                    s.extend(key_badge("Tab", "Next"));
                    s.extend(key_badge("q", "Quit"));
                }
                Tab::Output => {
                    s.extend(key_badge("j/k", "Scroll"));
                    s.extend(key_badge("g/G", "Top/Bot"));
                    s.extend(key_badge("Tab", "Next"));
                    s.extend(key_badge("q", "Quit"));
                }
                Tab::Library => {
                    s.extend(key_badge("/", "Search"));
                    s.extend(key_badge("i", "Install"));
                    s.extend(key_badge("d", "Delete"));
                    s.extend(key_badge("r", "Refresh"));
                    s.extend(key_badge("j/k", "Select"));
                    s.extend(key_badge("Esc", "Installed"));
                    s.extend(key_badge("q", "Quit"));
                }
                Tab::Devices => {
                    s.extend(key_badge("r", "Refresh"));
                    s.extend(key_badge("⏎", "Select"));
                    s.extend(key_badge("j/k", "Nav"));
                    s.extend(key_badge("q", "Quit"));
                }
                Tab::Serial => {
                    if app.upload_monitor.is_some() {
                        s.extend(key_badge("s", "Stop Monitor"));
                        s.extend(key_badge("Esc", "Abort"));
                        s.extend(key_badge("j/k", "Scroll"));
                        s.extend(key_badge("q", "Quit"));
                    } else {
                        s.extend(key_badge("m", "Connect"));
                        s.extend(key_badge("s", "Stop"));
                        s.extend(key_badge("i", "Input"));
                        s.extend(key_badge("j/k", "Scroll"));
                        s.extend(key_badge("q", "Quit"));
                    }
                }
            }
            s
        }
    };

    let bar = Paragraph::new(Line::from(spans)).style(Style::default().bg(BAR_BG));
    frame.render_widget(bar, area);
}

// ── Port picker popup ───────────────────────────────────

fn render_port_picker(frame: &mut Frame, app: &App) {
    let area = frame.area();

    // Center popup: 50 wide, up to 14 tall
    let popup_width = 50u16.min(area.width.saturating_sub(4));
    let list_height = app.port_picker_items.len() as u16 + 2; // +2 for border
    let popup_height = list_height.clamp(5, 14).min(area.height.saturating_sub(4));
    let x = (area.width.saturating_sub(popup_width)) / 2;
    let y = (area.height.saturating_sub(popup_height)) / 2;
    let popup_area = Rect::new(x, y, popup_width, popup_height);

    // Clear background behind popup
    frame.render_widget(Clear, popup_area);

    let upload_monitor_mode = app.popup == Some(Popup::PortPickerUploadMonitor);

    let loading_suffix = if app.port_picker_loading { " (scanning)" } else { "" };
    let (title, title_color) = if upload_monitor_mode {
        (
            format!(" Select Port - Upload & Monitor{loading_suffix} "),
            WARN,
        )
    } else {
        (
            format!(" Select Upload Port{loading_suffix} "),
            ACCENT,
        )
    };

    let hint = if upload_monitor_mode {
        " j/k:Nav  Enter:Upload+Monitor  Esc:Cancel "
    } else {
        " j/k:Nav  Enter:Upload  Esc:Cancel "
    };

    let block = Block::default()
        .borders(Borders::ALL)
        .border_set(border::ROUNDED)
        .border_style(Style::default().fg(title_color))
        .title(title)
        .title_style(
            Style::default()
                .fg(title_color)
                .add_modifier(Modifier::BOLD),
        )
        .title_bottom(
            Line::from(Span::styled(hint, Style::default().fg(DIM))).right_aligned(),
        )
        .style(Style::default().bg(Color::Rgb(30, 33, 39)));

    let inner = block.inner(popup_area);
    frame.render_widget(block, popup_area);

    if app.port_picker_loading && app.port_picker_items.len() <= 1 {
        let spinner = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
        let spin = spinner[(app.frame as usize / 2) % spinner.len()];
        let msg = Paragraph::new(vec![
            Line::from(vec![
                Span::styled(format!("  {spin} "), Style::default().fg(WARN)),
                Span::styled("Scanning for devices...", Style::default().fg(DIM)),
            ]),
            Line::from(Span::styled(
                "  (\"Auto\" can be confirmed now)",
                Style::default().fg(DIM),
            )),
        ]);
        frame.render_widget(msg, inner);
        return;
    }

    let items: Vec<ListItem> = app
        .port_picker_items
        .iter()
        .enumerate()
        .map(|(i, label)| {
            let selected = i == app.port_picker_selected;
            let marker = if selected { "▸ " } else { "  " };
            let line = Line::from(vec![
                Span::styled(
                    marker,
                    Style::default().fg(if selected { ACCENT } else { DIM }),
                ),
                Span::styled(
                    label.as_str(),
                    Style::default().fg(if selected { FG_BRIGHT } else { FG }),
                ),
            ]);
            let style = if selected {
                Style::default().bg(SURFACE_HL)
            } else {
                Style::default()
            };
            ListItem::new(line).style(style)
        })
        .collect();

    let list = List::new(items);
    frame.render_widget(list, inner);
}
