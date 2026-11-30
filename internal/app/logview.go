// Package ui renders the terminal screen: sidebar, tab bar, all five tab
// views, the status/keybind bars, and the port picker overlay.
package app

import (
	"strconv"
	"strings"

	"github.com/charmbracelet/lipgloss"
	"github.com/charmbracelet/x/ansi"
)

// scrollChar returns the scrollbar symbol for row i of innerH rows.
func scrollChar(i, innerH, total int) string {
	if total <= innerH {
		return "│"
	}
	if i == 0 {
		return "↑"
	}
	if i == innerH-1 {
		return "↓"
	}
	content := total - innerH
	start := scrollThumbPos
	if content <= 0 {
		return "│"
	}
	frac := float64(start) / float64(content)
	row := 1 + int(frac*float64(innerH-3))
	if row < 1 {
		row = 1
	}
	if row > innerH-2 {
		row = innerH - 2
	}
	if i == row {
		return "█"
	}
	return "│"
}

// scrollThumbPos is set per log pane before rendering rows; it is the first
// visible logical line index.
var scrollThumbPos int

// wrapText splits text into visual rows of at most width display columns,
// honouring East Asian wide characters.
func wrapText(text string, width int, wrap bool) []string {
	if !wrap || width <= 0 {
		return []string{text}
	}
	if ansi.StringWidth(text) <= width {
		return []string{text}
	}
	var out []string
	var cur strings.Builder
	curW := 0
	for _, r := range text {
		cw := runeWidth(r)
		if curW+cw > width && cur.Len() > 0 {
			out = append(out, cur.String())
			cur.Reset()
			curW = 0
		}
		cur.WriteRune(r)
		curW += cw
	}
	if cur.Len() > 0 {
		out = append(out, cur.String())
	}
	if len(out) == 0 {
		out = []string{""}
	}
	return out
}

func runeWidth(r rune) int {
	return lipgloss.Width(string(r))
}

// logRow is one visual row of a log pane: text plus the logical line number.
type logRow struct {
	text string
	num  int
}

// visibleRows slices log lines for the viewport, expanding wrapped lines into
// the visual rows they occupy.
func visibleRows(lines []string, scroll int, follow bool, innerHeight, width int, wrap bool, gutterWidth int) []logRow {
	if innerHeight == 0 {
		return nil
	}
	textW := logTextWidth(width, gutterWidth)
	var out []logRow
	if follow {
		// Walk backwards from the newest line until the viewport is full.
		for i := len(lines) - 1; i >= 0; i-- {
			parts := wrapText(lines[i], textW, wrap)
			for j := len(parts) - 1; j >= 0; j-- {
				out = append(out, logRow{parts[j], i + 1})
				if len(out) >= innerHeight {
					break
				}
			}
			if len(out) >= innerHeight {
				break
			}
		}
		for a, b := 0, len(out)-1; a < b; a, b = a+1, b-1 {
			out[a], out[b] = out[b], out[a]
		}
		return out
	}
	start := scroll
	if start > len(lines)-1 {
		start = len(lines) - 1
	}
	if start < 0 {
		start = 0
	}
	for i := start; i < len(lines); i++ {
		for _, part := range wrapText(lines[i], textW, wrap) {
			out = append(out, logRow{part, i + 1})
			if len(out) >= innerHeight {
				return out
			}
		}
	}
	return out
}

// logTextWidth is the column width available to log text: panel inner width
// minus the gutter and the scrollbar column.
func logTextWidth(innerWidth, gutterWidth int) int {
	w := innerWidth - gutterWidth - 2 - 1
	if w < 1 {
		return 1
	}
	return w
}

// logGutter renders the right-aligned line-number gutter, no divider bar.
func logGutter(num, width int) string {
	s := strconv.Itoa(num)
	for len(s) < width {
		s = " " + s
	}
	return s + "  "
}
