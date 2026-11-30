package app

import (
	"path/filepath"
	"strconv"
	"strings"

	"github.com/charmbracelet/lipgloss"
	"github.com/charmbracelet/x/ansi"

	"pio-tui/internal/pio"
	"pio-tui/internal/theme"
)

// View implements tea.Model; it draws the whole screen.
func (m *Model) View() string {
	w, h := m.width, m.height
	if w == 0 || h == 0 {
		return ""
	}

	var screen string
	if w >= SidebarMinWidth {
		screen = m.renderWide(w, h)
	} else {
		screen = m.renderNarrow(w, h)
	}

	if m.popup != popupNone {
		screen = overlay(screen, m.renderPortPicker(w, h))
	}

	// Exact dimensions: clip and pad every line with the background.
	lines := strings.Split(screen, "\n")
	out := make([]string, 0, h)
	for i := range h {
		if i < len(lines) {
			out = append(out, theme.CutPad(lines[i], w))
		} else {
			out = append(out, theme.BgSpaces(w))
		}
	}
	return strings.Join(out, "\n")
}

// overlay composites popup rows (already offset, exactly pw wide) onto base.
func overlay(base string, rows []overlayRow) string {
	baseLines := strings.Split(base, "\n")
	for _, r := range rows {
		if r.y >= len(baseLines) {
			break
		}
		left := ansi.Cut(baseLines[r.y], 0, r.x)
		right := ansi.Cut(baseLines[r.y], r.x+r.w, 1<<30)
		baseLines[r.y] = left + theme.CutPad(r.text, r.w) + right
	}
	return strings.Join(baseLines, "\n")
}

// overlayRow is one line of a popup, positioned on screen.
type overlayRow struct {
	y, x, w int
	text    string
}

func (m *Model) renderWide(w, h int) string {
	side := theme.DrawBox(theme.BoxOpts{
		Width:   SidebarWidth,
		Height:  h,
		Border:  theme.Border,
		Title:   []theme.Span{theme.Sp(" pio-tui ", theme.SBold(theme.Accent))},
		Content: m.sidebarLines(h - 2),
	})
	right := m.renderContent(w-SidebarWidth, h-2) + "\n" + m.renderStatusBar(w-SidebarWidth) + "\n" + m.renderKeybinds(w-SidebarWidth)

	sideLines := strings.Split(side, "\n")
	rightLines := strings.Split(right, "\n")
	out := make([]string, 0, h)
	for i := range h {
		left := ""
		if i < len(sideLines) {
			left = sideLines[i]
		}
		row := theme.CutPad(left, SidebarWidth)
		if i < len(rightLines) {
			row += rightLines[i]
		} else {
			row += theme.BgSpaces(w - SidebarWidth)
		}
		out = append(out, row)
	}
	return strings.Join(out, "\n")
}

func (m *Model) renderNarrow(w, h int) string {
	tabs := m.renderTabs(w, 3)
	content := m.renderContent(w, h-4)
	status := m.renderStatusBar(w)
	binds := m.renderKeybinds(w)
	return strings.Join([]string{tabs, content, status, binds}, "\n")
}

// ── Sidebar ─────────────────────────────────────────────────

func (m *Model) sidebarLines(innerH int) []string {
	var lines []string
	for i, t := range allTabs {
		active := m.tab == t
		mark, label := "  ", strconv.Itoa(i+1)+" "+t.label()
		if active {
			mark = "▸ "
		}
		labelStyle := theme.S(theme.Dim)
		if active {
			labelStyle = theme.SBold(theme.FGBright)
		}
		lines = append(lines, theme.RenderSpans([]theme.Span{
			theme.Sp(mark, theme.S(theme.Accent)),
			theme.Sp(label, labelStyle),
		}))
	}

	// Environments — sentence case, no tracked-out caps.
	if innerH > 11 && len(m.environments) > 0 {
		lines = append(lines, "", theme.S(theme.Dim).Render("Environments"))
		for i := range min(3, len(m.environments)) {
			env := m.environments[i]
			sel := i == m.selectedEnv
			name := "  " + env.Name
			if sel {
				name = "▸ " + env.Name
			}
			style := theme.S(theme.FG)
			if sel {
				style = theme.SBold(theme.FGBright)
			}
			lines = append(lines, style.Render(name))
		}
	}

	// Port and baud live only here — the single source for serial targeting.
	lines = append(lines, "", theme.S(theme.Dim).Render("Port"))
	port := m.serialPort
	if port == "" && m.selectedEnv < len(m.environments) && m.environments[m.selectedEnv].UploadPort != nil {
		port = *m.environments[m.selectedEnv].UploadPort
	}
	if port != "" {
		color := theme.FG
		if m.serialActive {
			color = theme.Accent
		}
		lines = append(lines, theme.RenderSpans([]theme.Span{
			theme.Sp("  "+port, theme.S(color)),
		}))
	} else {
		lines = append(lines, theme.S(theme.Dim).Render("  none"))
	}

	// State dot — the only status indicator on the rail.
	state, stateColor := "idle", theme.Dim
	if m.uploadMonitor == uploadUploading {
		state, stateColor = "uploading", theme.Warn
	} else if m.serialActive {
		state, stateColor = "monitoring", theme.Accent
	} else if m.commandRunning {
		state, stateColor = "busy", theme.Warn
	}
	lines = append(lines, "", theme.RenderSpans([]theme.Span{
		theme.Sp("● ", theme.S(stateColor)),
		theme.Sp(state, theme.S(theme.Dim)),
	}))
	return lines
}

// ── Tab bar (narrow layout) ─────────────────────────────────

func (m *Model) renderTabs(w, h int) string {
	showLabels := w >= 76
	var items []string
	for i, t := range allTabs {
		active := m.tab == t
		numStyle, labelStyle := theme.S(theme.Dim), theme.S(theme.Dim)
		colonStyle := theme.S(theme.Border)
		if active {
			onBG := func(s lipgloss.Style) lipgloss.Style { return s.Background(theme.TabActBG) }
			numStyle = onBG(theme.SBold(theme.Accent))
			labelStyle = onBG(theme.SBold(theme.FGBright))
		}
		var item string
		if showLabels {
			item = theme.RenderSpans([]theme.Span{
				theme.Sp(strconv.Itoa(i+1), numStyle),
				theme.Sp(":", colonStyle),
				theme.Sp(t.label(), labelStyle),
			})
		} else {
			item = theme.RenderSpans([]theme.Span{theme.Sp(strconv.Itoa(i+1), numStyle)})
		}
		items = append(items, item)
	}
	divider := theme.S(theme.Border).Render(" │ ")
	joined := strings.Join(items, divider)
	return theme.DrawBox(theme.BoxOpts{
		Width:   w,
		Height:  h,
		Border:  theme.Border,
		Title:   []theme.Span{theme.Sp(" pio-tui ", theme.SBold(theme.Accent))},
		Content: []string{joined},
	})
}

// ── Content dispatch ────────────────────────────────────────

func (m *Model) renderContent(w, h int) string {
	switch m.tab {
	case tabProject:
		return m.renderProject(w, h)
	case tabOutput:
		return m.renderOutput(w, h)
	case tabLibrary:
		return m.renderLibrary(w, h)
	case tabDevices:
		return m.renderDevices(w, h)
	case tabSerial:
		return m.renderSerial(w, h)
	}
	return ""
}

// ── Project tab ─────────────────────────────────────────────

func (m *Model) renderProject(w, h int) string {
	title := []theme.Span{theme.Sp(" Project ", theme.SBold(theme.Accent))}
	if !m.hasProject {
		return theme.DrawBox(theme.BoxOpts{
			Width: w, Height: h, Border: theme.Dim, Title: title,
			Content: []string{
				"",
				"  " + theme.S(theme.Warn).Render("!") + " " + theme.S(theme.FGBright).Render("No platformio.ini found."),
				"",
				theme.S(theme.Dim).Render("    Pass a project directory as an argument, or cd into one."),
			},
		})
	}

	innerH := h - 2
	envH := innerH - 2 - 3
	if envH < 1 {
		envH = 1
	}

	dirName := filepath.Base(m.projectDir)
	info := theme.RenderSpans([]theme.Span{
		theme.Sp(dirName, theme.SBold(theme.FGBright)),
		theme.Sp("  "+m.projectDir, theme.SItalic(theme.Dim)),
	})

	envTitle := "Environments"
	if n := len(m.environments); n > 0 {
		envTitle = "Environments (" + strconv.Itoa(n) + ")"
	}
	envLines := []string{theme.SectionRule(w-4, envTitle)}
	for i, env := range m.environments {
		sel := i == m.selectedEnv
		bg := theme.BG
		if sel {
			bg = theme.SurfHL
		}
		on := func(s lipgloss.Style) lipgloss.Style { return s.Background(bg) }
		mark := "  "
		if sel {
			mark = "▸ "
		}
		row := []theme.Span{
			theme.Sp(mark, on(theme.S(theme.Accent))), // dim when unselected below
			theme.Sp(env.Name, on(theme.SBold(theme.FGBright))),
			theme.Sp("  "+pio.DerefOr(env.Board, "?"), on(theme.S(theme.Accent))),
			theme.Sp("·"+pio.DerefOr(env.Platform, "?"), on(theme.S(theme.Accent2))),
		}
		if !sel {
			row[0] = theme.Sp(mark, theme.S(theme.Dim))
			row[1] = theme.Sp(env.Name, theme.SBold(theme.FG))
			row[2] = theme.Sp("  "+pio.DerefOr(env.Board, "?"), theme.S(theme.Dim))
			row[3] = theme.Sp("·"+pio.DerefOr(env.Platform, "?"), theme.S(theme.Dim))
		}
		if fw := pio.DerefOr(env.Framework, ""); fw != "" {
			row = append(row, theme.Sp("·"+fw, on(theme.S(theme.Dim))))
		}
		if env.UploadPort != nil {
			row = append(row, theme.Sp("·"+*env.UploadPort, on(theme.S(theme.Accent))))
		}
		if env.MonitorSpeed != nil {
			row = append(row, theme.Sp(" @"+strconv.Itoa(int(*env.MonitorSpeed)), on(theme.S(theme.Dim))))
		}
		envLines = append(envLines, theme.RenderSpans(row))
	}

	// Clip the environment list to its area (header excluded).
	if len(envLines)-1 > envH {
		envLines = append(envLines[:1], envLines[1:1+envH]...)
	}

	actionSpans := []theme.Span{theme.Sp("  ", theme.S(theme.FG))}
	actionSpans = append(actionSpans, theme.KeyBadge("b", "build")...)
	actionSpans = append(actionSpans, theme.KeyBadge("u", "upload")...)
	actionSpans = append(actionSpans, theme.KeyBadge("x", "clean")...)
	actionSpans = append(actionSpans, theme.KeyBadge("m", "monitor")...)

	content := []string{info, ""}
	content = append(content, envLines...)
	content = append(content,
		theme.S(theme.Dim).Render("├"+strings.Repeat("─", w-6)+"┤"),
		theme.RenderSpans(actionSpans),
	)
	return theme.DrawBox(theme.BoxOpts{Width: w, Height: h, Border: theme.Dim, Title: title, Content: content})
}

// ── Output tab ──────────────────────────────────────────────

func (m *Model) renderOutput(w, h int) string {
	var title []theme.Span
	switch {
	case m.commandRunning:
		title = []theme.Span{theme.Sp(" "+m.spinner.View()+" "+m.lastCommand+" ", theme.SBold(theme.Warn))}
	case m.lastSuccess != nil:
		icon, color := "✗", theme.Err
		if *m.lastSuccess {
			icon, color = "✓", theme.Success
		}
		title = []theme.Span{theme.Sp(" "+icon+" "+m.lastCommand+" ", theme.SBold(color))}
	default:
		title = []theme.Span{theme.Sp(" Build log ", theme.SBold(theme.Accent))}
	}

	if len(m.outputLines) == 0 {
		return theme.DrawBox(theme.BoxOpts{
			Width: w, Height: h, Border: theme.Dim, Title: title,
			Content: []string{
				"",
				"  " + theme.S(theme.Dim).Render("No output yet — start a build with b."),
			},
		})
	}

	innerH := h - 2
	innerW := w - 4
	total := len(m.outputLines)
	gutterWidth := len(strconv.Itoa(max(1, total)))
	rows := visibleRows(m.outputLines, m.outputScroll, m.outputFollow, innerH, innerW, m.wrap, gutterWidth)

	lastShown := 0
	if len(rows) > 0 {
		lastShown = rows[len(rows)-1].num
	}
	pct := 100
	if total > 0 {
		pct = lastShown * 100 / total
	}
	followMark := "↓"
	if !m.outputFollow {
		followMark = "‖"
	}
	wrapMark := "wrap"
	if !m.wrap {
		wrapMark = "nowrap"
	}
	scrollColor := theme.Dim
	if !m.outputFollow {
		scrollColor = theme.Warn
	}
	bottom := []theme.Span{theme.Sp(" "+followMark+" "+strconv.Itoa(lastShown)+"/"+strconv.Itoa(total)+" ("+strconv.Itoa(pct)+"%) "+wrapMark+" ", theme.S(scrollColor))}

	content := m.renderLogRows(rows, gutterWidth, innerW, total, innerH, m.outputFollow, outputTextColor)
	return theme.DrawBox(theme.BoxOpts{Width: w, Height: h, Border: theme.Dim, Title: title, Bottom: bottom, Content: content})
}

// renderLogRows renders gutter + colored text + a scrollbar column.
func (m *Model) renderLogRows(rows []logRow, gutterWidth, innerW, total, innerH int, follow bool, colorer func(string) lipgloss.Color) []string {
	if follow && total > innerH {
		scrollThumbPos = total - innerH
	} else if len(rows) > 0 {
		scrollThumbPos = rows[0].num - 1
	} else {
		scrollThumbPos = 0
	}
	out := make([]string, 0, innerH)
	for i := range innerH {
		var line string
		if i < len(rows) {
			r := rows[i]
			line = theme.S(theme.Dim).Render(logGutter(r.num, gutterWidth)) +
				theme.S(colorer(r.text)).Render(r.text)
		} else {
			line = theme.S(theme.Dim).Render(strings.Repeat(" ", gutterWidth) + " │ ")
		}
		line += theme.S(theme.Dim).Render(scrollChar(i, innerH, total))
		out = append(out, line)
	}
	return out
}

func outputTextColor(text string) lipgloss.Color {
	switch {
	case strings.Contains(text, "ERROR") || strings.Contains(text, "error") || strings.Contains(text, "FAILED"):
		return theme.Err
	case strings.Contains(text, "WARNING") || strings.Contains(text, "warning"):
		return theme.Warn
	case strings.Contains(text, "SUCCESS") || strings.HasPrefix(text, "══"):
		return theme.Success
	case strings.HasPrefix(text, "──") || strings.HasPrefix(text, "Processing"):
		return theme.Accent
	}
	return theme.FG
}

func paneTextColor(text string) lipgloss.Color {
	switch {
	case strings.Contains(text, "ERROR") || strings.Contains(text, "FAILED") || strings.Contains(text, "error"):
		return theme.Err
	case strings.Contains(text, "WARNING") || strings.Contains(text, "warning"):
		return theme.Warn
	case strings.Contains(text, "SUCCESS") || strings.Contains(text, "Writing") || strings.Contains(text, "Hash of data"):
		return theme.Success
	}
	return theme.FG
}
