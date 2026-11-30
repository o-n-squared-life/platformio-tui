package app

import (
	"strings"

	"github.com/charmbracelet/lipgloss"
	"github.com/charmbracelet/x/ansi"

	"pio-tui/internal/theme"
)

// ── Port picker popup ───────────────────────────────────────

func (m *Model) renderPortPicker(w, h int) []overlayRow {
	pw := min(54, w-4)
	if pw < 10 {
		pw = w
	}
	listH := len(m.portPickerItems) + 2
	ph := min(max(listH, 6), 16)
	if ph > h-4 {
		ph = max(2, h-4)
	}
	x := (w - pw) / 2
	y := (h - ph) / 2
	if y < 0 {
		y = 0
	}

	uploadMonitorMode := m.popup == popupPortPickerUploadMonitor
	typing := m.mode == modePortInput

	suffix := ""
	if m.portPickerLoading {
		suffix = " (scanning)"
	}
	titleColor := theme.Accent
	titleText := " Select upload port" + suffix + " "
	if uploadMonitorMode {
		titleColor = theme.Warn
		titleText = " Upload & monitor — select port" + suffix + " "
	}

	action := "upload"
	if uploadMonitorMode {
		action = "upload & monitor"
	}
	hint := " j/k nav · Enter " + action + " · p type a port · Esc cancel "
	if typing {
		hint = " Enter " + action + " · Esc cancel "
	}

	var content []string
	if typing {
		content = []string{
			"",
			"  Port: " + m.portInput.View(),
			"",
			theme.S(theme.Dim).Render("  e.g. /dev/ttyUSB0 or /dev/serial/by-id/…"),
		}
	} else {
		for i, opt := range m.portPickerItems {
			sel := i == m.portPickerSelected
			bg := theme.BG
			if sel {
				bg = theme.SurfHL
			}
			on := func(s lipgloss.Style) lipgloss.Style { return s.Background(bg) }
			mark := "  "
			if sel {
				mark = "▸ "
			}
			markStyle := on(theme.S(theme.Dim))
			if sel {
				markStyle = on(theme.S(theme.Accent))
			}
			badge, badgeColor := "    ", theme.Dim
			if opt.fromINI {
				badge, badgeColor = "ini ", theme.Accent2
			}
			labelStyle := on(theme.S(theme.FG))
			if sel {
				labelStyle = on(theme.S(theme.FGBright))
			}
			if opt.typePrompt {
				labelStyle = on(theme.SItalic(theme.FG))
			}
			line := theme.RenderSpans([]theme.Span{
				theme.Sp(mark, markStyle),
				theme.Sp(badge, theme.S(badgeColor)),
				theme.Sp(opt.label, labelStyle),
			})
			if m.portPickerLoading && opt.typePrompt {
				line += theme.S(theme.Dim).Render("  " + m.spinner.View())
			}
			content = append(content, line)
		}
	}

	popup := theme.DrawBox(theme.BoxOpts{
		Width: pw, Height: ph, Border: titleColor,
		Title:   []theme.Span{theme.Sp(titleText, theme.SBold(titleColor))},
		Bottom:  []theme.Span{theme.Sp(hint, theme.S(theme.Dim))},
		Content: content,
	})

	rows := make([]overlayRow, 0, ph)
	for i, line := range strings.Split(popup, "\n") {
		rows = append(rows, overlayRow{y: y + i, x: x, w: pw, text: line})
	}
	return rows
}

// ── Status bar ──────────────────────────────────────────────

// renderStatusBar keeps one state indicator: a colored dot, then the message.
func (m *Model) renderStatusBar(w int) string {
	text := m.statusText()
	dot, dotColor := "·", theme.Dim
	switch {
	case m.commandRunning:
		dot, dotColor = "●", theme.Warn
	case m.serialActive:
		dot, dotColor = "●", theme.Accent
	case m.lastSuccess != nil && !*m.lastSuccess:
		dot, dotColor = "✗", theme.Err
	case m.lastSuccess != nil:
		dot, dotColor = "✓", theme.Accent
	}
	line := theme.SBar(dotColor).Render(" "+dot+" ") +
		theme.SBar(theme.FG).Render(text)
	return line + theme.BarSpaces(w-ansi.StringWidth(line))
}

// ── Keybinds bar ────────────────────────────────────────────

// renderKeybinds shows the mode's primary actions only — max four badges,
// the 1-to-3 rule applied to the command bar.
func (m *Model) renderKeybinds(w int) string {
	var spans []theme.Span
	spans = append(spans, theme.Sp(" ", theme.SBar(theme.FG)))
	switch m.mode {
	case modeSearch:
		spans = append(spans, theme.KeyBadge("Type", "search")...)
		spans = append(spans, theme.KeyBadge("Enter", "submit")...)
		spans = append(spans, theme.KeyBadge("Esc", "cancel")...)
	case modeSerialInput:
		spans = append(spans, theme.KeyBadge("Type", "send")...)
		spans = append(spans, theme.KeyBadge("Enter", "send")...)
		spans = append(spans, theme.KeyBadge("Esc", "back")...)
	case modePortInput:
		spans = append(spans, theme.KeyBadge("Type", "port path")...)
		spans = append(spans, theme.KeyBadge("Enter", "confirm")...)
		spans = append(spans, theme.KeyBadge("Esc", "cancel")...)
	default:
		switch m.tab {
		case tabProject:
			spans = append(spans, theme.KeyBadge("b", "build")...)
			spans = append(spans, theme.KeyBadge("u", "upload")...)
			spans = append(spans, theme.KeyBadge("m", "monitor")...)
			spans = append(spans, theme.KeyBadge("j/k", "select")...)
		case tabOutput:
			spans = append(spans, theme.KeyBadge("b", "build")...)
			spans = append(spans, theme.KeyBadge("j/k", "scroll")...)
			spans = append(spans, theme.KeyBadge("G", "follow")...)
			spans = append(spans, theme.KeyBadge("w", "wrap")...)
		case tabLibrary:
			spans = append(spans, theme.KeyBadge("/", "search")...)
			spans = append(spans, theme.KeyBadge("i", "install")...)
			spans = append(spans, theme.KeyBadge("d", "remove")...)
			spans = append(spans, theme.KeyBadge("r", "refresh")...)
		case tabDevices:
			spans = append(spans, theme.KeyBadge("r", "rescan")...)
			spans = append(spans, theme.KeyBadge("Enter", "pin")...)
			spans = append(spans, theme.KeyBadge("j/k", "nav")...)
		case tabSerial:
			if m.uploadMonitor != uploadNone {
				spans = append(spans, theme.KeyBadge("s", "stop")...)
				spans = append(spans, theme.KeyBadge("Esc", "abort")...)
				spans = append(spans, theme.KeyBadge("b", "rebuild")...)
			} else {
				spans = append(spans, theme.KeyBadge("m", "connect")...)
				spans = append(spans, theme.KeyBadge("i", "input")...)
				spans = append(spans, theme.KeyBadge("s", "stop")...)
				spans = append(spans, theme.KeyBadge("w", "wrap")...)
			}
		}
	}
	line := theme.RenderSpans(spans)
	return line + theme.BarSpaces(w-ansi.StringWidth(line))
}
