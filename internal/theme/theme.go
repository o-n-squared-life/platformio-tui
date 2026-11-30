// Package theme holds the color palette and the shared drawing primitives:
// styled spans, background-aware padding, and the rounded panel renderer that
// mirrors the ratatui Block of the original design.
package theme

import (
	"strings"

	"github.com/charmbracelet/lipgloss"
	"github.com/charmbracelet/x/ansi"
)

// Color palette — Technical Dense Terminal archetype: deep monochrome
// surfaces, precision emerald accent, amber alerts.
var (
	Accent   = lipgloss.Color("#10b981") // precision emerald
	Accent2  = lipgloss.Color("#58a6ff") // cool blue, metadata only
	Success  = lipgloss.Color("#10b981")
	Err      = lipgloss.Color("#f85149")
	Warn     = lipgloss.Color("#f59e0b")
	Dim      = lipgloss.Color("#6e7681") // secondary text
	Border   = lipgloss.Color("#24282c") // hairline containment
	BorderHL = lipgloss.Color("#383e44") // focused containment
	FG       = lipgloss.Color("#e6edf3") // main text
	FGBright = lipgloss.Color("#f0f6fc")
	Surface  = lipgloss.Color("#141618") // card background
	SurfHL   = lipgloss.Color("#1a1d20") // highlighted row
	BarBG    = lipgloss.Color("#141618") // status bar background
	TabActBG = lipgloss.Color("#1a1d20")
	BG       = lipgloss.Color("#0c0d0e") // terminal background
)

// S, SBold, SItalic style text with the app background; SBar styles the
// status/keybind bars.
func S(c lipgloss.Color) lipgloss.Style       { return lipgloss.NewStyle().Foreground(c).Background(BG) }
func SBold(c lipgloss.Color) lipgloss.Style   { return S(c).Bold(true) }
func SItalic(c lipgloss.Color) lipgloss.Style { return S(c).Italic(true) }
func SBar(c lipgloss.Color) lipgloss.Style {
	return lipgloss.NewStyle().Foreground(c).Background(BarBG)
}

// Span is one styled run of text.
type Span struct {
	Text  string
	Style lipgloss.Style
}

func Sp(text string, style lipgloss.Style) Span { return Span{text, style} }

func RenderSpans(spans []Span) string {
	var b strings.Builder
	for _, s := range spans {
		b.WriteString(s.Style.Render(s.Text))
	}
	return b.String()
}

func SpanWidth(spans []Span) int {
	return ansi.StringWidth(RenderSpans(spans))
}

// BgSpaces renders n spaces carrying the app background.
func BgSpaces(n int) string {
	if n <= 0 {
		return ""
	}
	return lipgloss.NewStyle().Background(BG).Render(strings.Repeat(" ", n))
}

func BarSpaces(n int) string {
	if n <= 0 {
		return ""
	}
	return lipgloss.NewStyle().Background(BarBG).Render(strings.Repeat(" ", n))
}

// CutPad truncates s to w display columns (ANSI-aware) and pads the remainder
// with background spaces.
func CutPad(s string, w int) string {
	if w <= 0 {
		return ""
	}
	s = ansi.Cut(s, 0, w)
	pad := w - ansi.StringWidth(s)
	if pad > 0 {
		s += BgSpaces(pad)
	}
	return s
}

// KeyBadge renders a highlighted key with a dim description.
func KeyBadge(key, desc string) []Span {
	return []Span{
		Sp(" ", lipgloss.NewStyle().Background(BarBG)),
		Sp(key, lipgloss.NewStyle().Foreground(BarBG).Background(Accent).Bold(true)),
		Sp(" "+desc, SBar(Dim)),
	}
}

// BoxOpts describes a bordered panel with optional title and bottom-right
// caption, mirroring the ratatui Block of the original.
type BoxOpts struct {
	Width, Height int
	Border        lipgloss.Color
	Title         []Span
	Bottom        []Span
	Content       []string
}

// DrawBox renders a rounded panel. Content entries may themselves be
// multi-line (nested boxes); extra rows are dropped, short panels are filled
// with background.
func DrawBox(o BoxOpts) string {
	w, h := o.Width, o.Height
	if w < 2 || h < 2 {
		return ""
	}
	br := S(o.Border)
	dash := br.Render
	innerW := w - 2
	innerH := h - 2

	var b strings.Builder

	title := RenderSpans(o.Title)
	tw := ansi.StringWidth(title)
	maxTitle := w - 2
	if tw > maxTitle {
		title = ansi.Truncate(title, maxTitle, "")
		tw = maxTitle
	}
	b.WriteString(br.Render("╭"))
	b.WriteString(title)
	if d := w - 2 - tw; d > 0 {
		b.WriteString(dash(strings.Repeat("─", d)))
	}
	b.WriteString(br.Render("╮"))
	b.WriteString("\n")

	var flat []string
	for _, entry := range o.Content {
		flat = append(flat, strings.Split(entry, "\n")...)
	}
	for i := range innerH {
		b.WriteString(br.Render("│"))
		b.WriteString(BgSpaces(1))
		if i < len(flat) {
			b.WriteString(CutPad(flat[i], innerW-2))
		} else {
			b.WriteString(BgSpaces(innerW - 2))
		}
		b.WriteString(BgSpaces(1))
		b.WriteString(br.Render("│"))
		b.WriteString("\n")
	}

	bottom := RenderSpans(o.Bottom)
	bw := ansi.StringWidth(bottom)
	maxBottom := w - 4
	if bw > maxBottom {
		bottom = ansi.Truncate(bottom, maxBottom, "")
		bw = maxBottom
	}
	b.WriteString(br.Render("╰"))
	if o.Bottom == nil {
		b.WriteString(dash(strings.Repeat("─", w-2)))
	} else {
		if d := w - 2 - bw; d > 0 {
			b.WriteString(dash(strings.Repeat("─", d)))
		}
		b.WriteString(bottom)
	}
	b.WriteString(br.Render("╯"))

	return b.String()
}

// SectionRule renders the "├─ Title ─┤" divider used inside panels.
func SectionRule(w int, title string) string {
	if w < 4 {
		return ""
	}
	head := S(Accent2).Render(" " + title + " ")
	tw := ansi.StringWidth(head)
	rem := w - 2 - tw
	if rem < 0 {
		head = ansi.Truncate(head, w-2, "")
		tw = w - 2
		rem = 0
	}
	return S(Border).Render("├") + head + S(Border).Render(strings.Repeat("─", rem)+"┤")
}
