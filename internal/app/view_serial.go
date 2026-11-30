package app

import (
	"strconv"
	"strings"

	"github.com/charmbracelet/lipgloss"
	"github.com/charmbracelet/x/ansi"

	"pio-tui/internal/theme"
)

// ── Library tab ─────────────────────────────────────────────

func (m *Model) renderLibrary(w, h int) string {
	viewLabel := "Installed"
	if m.libView == libSearch {
		viewLabel = "search"
	}
	return theme.DrawBox(theme.BoxOpts{
		Width: w, Height: h, Border: theme.Dim,
		Title:   []theme.Span{theme.Sp(" Libraries ", theme.SBold(theme.Accent))},
		Bottom:  []theme.Span{theme.Sp(" "+viewLabel+" ", theme.S(theme.Accent2))},
		Content: m.libraryContent(w-4, h-2),
	})
}

func (m *Model) libraryContent(innerW, innerH int) []string {
	if m.libView == libSearch {
		return m.libSearchContent(innerW, innerH)
	}
	return m.libInstalledContent(innerW, innerH)
}

func (m *Model) libSearchContent(innerW, innerH int) []string {
	searchH := 3
	resultsH := innerH - searchH
	if resultsH < 1 {
		resultsH = 1
	}

	active := m.mode == modeSearch
	border := theme.Dim
	if active {
		border = theme.Accent
	}
	searchTitle := " Search "
	if active {
		searchTitle = " Search "
	}
	searchBox := theme.DrawBox(theme.BoxOpts{
		Width: innerW, Height: searchH, Border: border,
		Title:   []theme.Span{theme.Sp(searchTitle, theme.S(border))},
		Content: []string{m.searchInput.View()},
	})

	var results []string
	switch {
	case m.searchLoading:
		results = append(results, "",
			"  "+m.spinner.View()+" "+theme.S(theme.Dim).Render("Searching the PlatformIO registry..."))
	case len(m.searchResults) == 0 && m.searchInput.Value() == "":
		results = append(results, "",
			theme.S(theme.Dim).Render("  Search the registry with /"))
	case len(m.searchResults) == 0 && active:
		results = append(results, "",
			theme.S(theme.Dim).Render("  Submit with Enter"))
	case len(m.searchResults) == 0:
		results = append(results, "", theme.S(theme.Dim).Render("  No results found"))
	default:
		results = append(results, theme.SectionRule(innerW, "Results ("+strconv.Itoa(len(m.searchResults))+")"))
		for i, pkg := range m.searchResults {
			sel := i == m.libSelected
			bg := theme.BG
			if sel {
				bg = theme.SurfHL
			}
			on := func(s lipgloss.Style) lipgloss.Style { return s.Background(bg) }
			mark := "  "
			if sel {
				mark = "▸ "
			}
			verStyle := on(theme.S(theme.Accent2))
			if !sel {
				verStyle = theme.S(theme.Dim)
			}
			results = append(results, theme.RenderSpans([]theme.Span{
				theme.Sp(mark, on(theme.S(theme.Accent))),
				theme.Sp(pkg.Name, on(theme.SBold(theme.FGBright))),
				theme.Sp("  v"+pkg.Version, verStyle),
			}))
		}
	}
	rows := append([]string{searchBox, ""}, results...)
	return rows
}

func (m *Model) libInstalledContent(innerW, innerH int) []string {
	if len(m.installedPkgs) == 0 {
		if m.libLoading {
			return []string{"",
				"  " + m.spinner.View() + " " + theme.S(theme.Dim).Render("Reading installed packages...")}
		}
		return []string{"",
			theme.S(theme.Dim).Render("  Nothing installed — rescan with r")}
	}
	out := []string{theme.SectionRule(innerW, "Installed ("+strconv.Itoa(len(m.installedPkgs))+")")}
	for i, pkg := range m.installedPkgs {
		sel := i == m.libSelected
		bg := theme.BG
		if sel {
			bg = theme.SurfHL
		}
		on := func(s lipgloss.Style) lipgloss.Style { return s.Background(bg) }
		mark := "  "
		if sel {
			mark = "▸ "
		}
		verStyle := on(theme.S(theme.Accent2))
		if !sel {
			verStyle = theme.S(theme.Dim)
		}
		out = append(out, theme.RenderSpans([]theme.Span{
			theme.Sp(mark, on(theme.S(theme.Accent))),
			theme.Sp("- ", on(theme.S(theme.Dim))),
			theme.Sp(pkg.Name, on(theme.SBold(theme.FGBright))),
			theme.Sp("  v"+pkg.Version, verStyle),
		}))
	}
	return out
}

// ── Devices tab ─────────────────────────────────────────────

func (m *Model) renderDevices(w, h int) string {
	title := []theme.Span{theme.Sp(" Devices ("+strconv.Itoa(len(m.devices))+") ", theme.SBold(theme.Accent))}
	if m.devicesLoading {
		title = []theme.Span{theme.Sp(" "+m.spinner.View()+" Scanning devices ", theme.S(theme.Warn))}
	}

	if len(m.devices) == 0 {
		var msg []string
		if m.devicesLoading {
			msg = []string{"", theme.S(theme.Dim).Render("  Asking PlatformIO for connected boards")}
		} else {
			msg = []string{"",
				"  " + theme.S(theme.Dim).Render("No devices — rescan with r.") +
					theme.S(theme.Dim).Render("")}
		}
		return theme.DrawBox(theme.BoxOpts{Width: w, Height: h, Border: theme.Dim, Title: title, Content: msg})
	}

	innerW := w - 4
	// Columns: marker 2, port 20, description and hwid split the rest.
	rem := innerW - 2 - 20
	if rem < 60 {
		rem = 60
	}
	descW := rem / 2
	hwidW := rem - descW

	header := theme.RenderSpans([]theme.Span{
		theme.Sp(padEnd("", 2), theme.SBold(theme.Accent)),
		theme.Sp(padEnd("Port", 20), theme.SBold(theme.Accent)),
		theme.Sp(padEnd("Description", descW), theme.SBold(theme.Accent)),
		theme.Sp(padEnd("HWID", hwidW), theme.SBold(theme.Accent)),
	})

	rule := theme.S(theme.Border).Render(strings.Repeat("─", innerW))
	out := []string{header, rule}
	for i, dev := range m.devices {
		sel := i == m.deviceSelected
		mark := " "
		if sel {
			mark = "▸"
		}
		markStyle, portStyle, descStyle, hwidStyle := theme.S(theme.FG), theme.S(theme.FG), theme.S(theme.FG), theme.S(theme.FG)
		if sel {
			markStyle, portStyle, descStyle, hwidStyle = theme.S(theme.FGBright), theme.S(theme.FGBright), theme.S(theme.FGBright), theme.S(theme.FGBright)
			bgStyle := func(s lipgloss.Style) lipgloss.Style { return s.Background(theme.SurfHL) }
			markStyle, portStyle, descStyle, hwidStyle = bgStyle(markStyle), bgStyle(portStyle), bgStyle(descStyle), bgStyle(hwidStyle)
		} else if i%2 == 1 {
			portStyle = theme.S(theme.FG).Background(theme.Surface)
			descStyle = portStyle
			hwidStyle = portStyle
			markStyle = portStyle
		}
		out = append(out, theme.RenderSpans([]theme.Span{
			theme.Sp(padEnd(mark, 2), markStyle),
			theme.Sp(padEnd(trunc(dev.Port, 20), 20), portStyle),
			theme.Sp(padEnd(trunc(dev.Description, descW), descW), descStyle),
			theme.Sp(padEnd(trunc(dev.HwID, hwidW), hwidW), hwidStyle),
		}))
	}
	return theme.DrawBox(theme.BoxOpts{Width: w, Height: h, Border: theme.Dim, Title: title, Content: out})
}

func padEnd(s string, w int) string {
	for lipgloss.Width(s) < w {
		s += " "
	}
	return s
}

func trunc(s string, w int) string {
	return ansi.Truncate(s, w, "")
}

// ── Serial tab ──────────────────────────────────────────────

func (m *Model) renderSerial(w, h int) string {
	if m.uploadMonitor != uploadNone {
		return m.renderUploadMonitor(w, h)
	}

	status, statusColor := "○ Disconnected", theme.Dim
	if m.serialActive {
		status, statusColor = "● Connected", theme.Success
	}
	followIcon := "↓"
	if !m.serialFollow {
		followIcon = "‖"
	}
	followColor := theme.Dim
	if !m.serialFollow {
		followColor = theme.Warn
	}
	wrapIcon := "wrap"
	if !m.wrap {
		wrapIcon = "nowrap"
	}
	border := theme.Dim
	if m.serialActive {
		border = theme.Success
	}

	if !m.serialActive && len(m.serialLines) == 0 {
		return theme.DrawBox(theme.BoxOpts{
			Width: w, Height: h, Border: border,
			Title:  []theme.Span{theme.Sp(" Serial monitor ", theme.SBold(theme.Accent))},
			Bottom: []theme.Span{theme.Sp(" "+followIcon+" "+wrapIcon+" ", theme.S(followColor)), theme.Sp(status, theme.S(statusColor))},
			Content: []string{
				"",
				theme.S(theme.Dim).Render("  Connect with m"),
			},
		})
	}

	innerH := h - 2
	logH := innerH - 3
	if logH < 1 {
		logH = 1
	}
	logW := w - 4

	// Serial log rows; the in-flight partial line is shown as the final row.
	total := len(m.serialLines)
	gutterWidth := len(strconv.Itoa(max(1, total)))
	rows := visibleRows(m.serialLines, m.serialScroll, m.serialFollow, logH, logW, m.wrap, gutterWidth)
	partial := m.serialPartial
	if !m.serialActive {
		partial = ""
	}
	capacity := logH
	if partial != "" {
		capacity = logH - 1
	}
	if len(rows) > capacity {
		rows = rows[:capacity]
	}
	logRows := append([]logRow{}, rows...)
	if partial != "" {
		logRows = append(logRows, logRow{partial, total + 1})
	}

	content := make([]string, 0, logH)
	if m.serialFollow && total > logH {
		scrollThumbPos = total - logH
	} else if len(rows) > 0 {
		scrollThumbPos = rows[0].num - 1
	} else {
		scrollThumbPos = 0
	}
	for i := range logH {
		var line string
		if i < len(logRows) {
			r := logRows[i]
			color := theme.FG
			if r.num == total+1 && partial != "" {
				color = theme.Accent
			}
			line = theme.S(theme.Dim).Render(logGutter(r.num, gutterWidth)) + theme.S(color).Render(r.text)
		} else {
			line = theme.S(theme.Dim).Render(strings.Repeat(" ", gutterWidth) + " │ ")
		}
		line += theme.S(theme.Dim).Render(scrollChar(i, logH, total))
		content = append(content, line)
	}

	// Serial input box.
	inputActive := m.mode == modeSerialInput
	inputBorder := theme.Dim
	if inputActive {
		inputBorder = theme.Accent
	}
	inputTitle := " Input "
	if inputActive {
		inputTitle = " Input "
	}
	inputBox := theme.DrawBox(theme.BoxOpts{
		Width: logW, Height: 3, Border: inputBorder,
		Title:   []theme.Span{theme.Sp(inputTitle, theme.S(inputBorder))},
		Content: []string{m.serialInput.View()},
	})
	content = append(content, inputBox)

	return theme.DrawBox(theme.BoxOpts{
		Width: w, Height: h, Border: border,
		Title:   []theme.Span{theme.Sp(" Serial monitor ", theme.SBold(theme.Accent))},
		Bottom:  []theme.Span{theme.Sp(" "+followIcon+" "+wrapIcon+" ", theme.S(followColor)), theme.Sp(status, theme.S(statusColor))},
		Content: content,
	})
}

// ── Upload & Monitor split view ─────────────────────────────

func (m *Model) renderUploadMonitor(w, h int) string {
	phase := m.uploadMonitor
	env := "?"
	if m.selectedEnv < len(m.environments) {
		env = m.environments[m.selectedEnv].Name
	}
	port := m.uploadMonitorPort
	if port == "" {
		port = "auto"
	}
	uploadDone := phase == uploadMonitoring

	// Header (3 rows) + body.
	headerH := 3
	bodyH := h - headerH
	if bodyH < 3 {
		bodyH = 3
	}

	upMark, upColor, upText := "[..]", theme.Warn, theme.Warn
	monMark, monColor, monText := "[--]", theme.Dim, theme.Dim
	if uploadDone {
		upMark, upColor, upText = "[OK]", theme.Success, theme.Success
		monMark, monColor, monText = "[ON]", theme.Success, theme.Success
	}
	headerTitle := []theme.Span{
		theme.Sp(" Upload & monitor  ", theme.SBold(theme.Accent)),
		theme.Sp(upMark, theme.SBold(upColor)),
		theme.Sp(" Upload ", theme.S(upText)),
		theme.Sp("→ ", theme.S(theme.Dim)),
		theme.Sp(monMark, theme.SBold(monColor)),
		theme.Sp(" Monitor ", theme.S(monText)),
	}
	note := theme.RenderSpans([]theme.Span{
		theme.Sp("  Uploading firmware", theme.S(theme.Warn)),
		theme.Sp(" — monitor will open automatically on success.", theme.S(theme.Dim)),
	})
	if uploadDone {
		note = theme.S(theme.Success).Render("  Upload complete. Serial monitor is live.")
	}
	header := theme.DrawBox(theme.BoxOpts{
		Width: w, Height: headerH, Border: theme.Dim,
		Title:   headerTitle,
		Bottom:  []theme.Span{theme.Sp(" "+env+" @ "+port+" ", theme.S(theme.Dim))},
		Content: []string{note},
	})

	// Body: upload log 40%, serial 60%.
	uploadH := bodyH * 40 / 100
	serialH := bodyH - uploadH
	if uploadH < 2 {
		uploadH = 2
	}
	if serialH < 2 {
		serialH = 2
	}

	uploadBorder, uploadTitleColor := theme.Warn, theme.Warn
	if uploadDone {
		uploadBorder, uploadTitleColor = theme.Success, theme.Success
	}
	uploadTotal := len(m.uploadOutputLines)
	uploadGutter := len(strconv.Itoa(max(1, uploadTotal)))
	uploadRows := visibleRows(m.uploadOutputLines, 0, true, uploadH-2, w-4, m.wrap, uploadGutter)
	uploadContent := m.renderLogRows(uploadRows, uploadGutter, w-4, uploadTotal, uploadH-2, true, paneTextColor)
	uploadBox := theme.DrawBox(theme.BoxOpts{
		Width: w, Height: uploadH, Border: uploadBorder,
		Title:   []theme.Span{theme.Sp(" Upload log ", theme.SBold(uploadTitleColor))},
		Content: uploadContent,
	})

	serialBorder, serialTitleColor := theme.Dim, theme.Dim
	if uploadDone {
		serialBorder, serialTitleColor = theme.Success, theme.Success
	}
	serialTitle := " Serial monitor · waiting "
	if uploadDone {
		serialTitle = " Serial monitor · live "
	}
	var serialContent []string
	if uploadDone && len(m.serialLines) > 0 {
		sTotal := len(m.serialLines)
		sGutter := len(strconv.Itoa(max(1, sTotal)))
		sRows := visibleRows(m.serialLines, 0, true, serialH-2, w-4, m.wrap, sGutter)
		serialContent = m.renderLogRows(sRows, sGutter, w-4, sTotal, serialH-2, true, paneTextColor)
	} else {
		serialContent = []string{theme.S(theme.Dim).Render("  Waiting for the upload to finish")}
	}
	serialBox := theme.DrawBox(theme.BoxOpts{
		Width: w, Height: serialH, Border: serialBorder,
		Title:   []theme.Span{theme.Sp(serialTitle, theme.SBold(serialTitleColor))},
		Content: serialContent,
	})

	return strings.Join([]string{header, uploadBox, serialBox}, "\n")
}
