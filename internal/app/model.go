package app

import (
	"path/filepath"

	"github.com/charmbracelet/bubbles/cursor"
	"github.com/charmbracelet/bubbles/spinner"
	"github.com/charmbracelet/bubbles/textinput"
	tea "github.com/charmbracelet/bubbletea"

	"pio-tui/internal/pio"
	"pio-tui/internal/serial"
	"pio-tui/internal/theme"
)

// Maximum number of log lines kept per buffer.
const logCapacity = 20_000

// Lines are dropped in blocks so the trim cost is amortised.
const logTrimBlock = 1_000

func trimLog(lines []string, scroll *int) []string {
	if len(lines) <= logCapacity+logTrimBlock {
		return lines
	}
	excess := len(lines) - logCapacity
	lines = append(lines[:0], lines[excess:]...)
	*scroll -= excess
	if *scroll < 0 {
		*scroll = 0
	}
	return lines
}

// uploadArgs builds the `pio run -t upload` argument list, optionally pinning
// a port.
func uploadArgs(envName string, port string) []string {
	args := []string{"run", "-t", "upload", "-e", envName}
	if port != "" {
		args = append(args, "--upload-port", port)
	}
	return args
}

type tab int

const (
	tabProject tab = iota
	tabOutput
	tabLibrary
	tabDevices
	tabSerial
)

var allTabs = []tab{tabProject, tabOutput, tabLibrary, tabDevices, tabSerial}
var tabLabels = []string{"Project", "Output", "Libraries", "Devices", "Serial"}
var tabIcons = []string{"PRJ", "OUT", "LIB", "DEV", "SER"}

func (t tab) index() int {
	for i, x := range allTabs {
		if x == t {
			return i
		}
	}
	return 0
}

func (t tab) label() string { return tabLabels[t.index()] }

type inputMode int

const (
	modeNormal inputMode = iota
	modeSearch
	modeSerialInput
	modePortInput
)

type popup int

const (
	popupNone popup = iota
	popupPortPicker
	popupPortPickerUploadMonitor
)

type uploadPhase int

const (
	uploadNone uploadPhase = iota
	uploadUploading
	uploadMonitoring
)

type libraryView int

const (
	libInstalled libraryView = iota
	libSearch
)

// portOption is one entry of the port picker. An empty value means "let
// PlatformIO decide"; typePrompt asks the user to type a path.
type portOption struct {
	label      string
	value      string
	typePrompt bool
	fromINI    bool
}

// Messages delivered by the app's own background goroutines.
type (
	devicesMsg  []pio.PioDevice
	packagesMsg []pio.PioPackage
	searchedMsg []pio.PioPackage
)

// Model holds all application state; it is a port of the Rust `App`.
type Model struct {
	width, height int
	program       *tea.Program

	tab   tab
	mode  inputMode
	popup popup

	projectDir   string
	hasProject   bool
	environments []pio.PioEnv
	selectedEnv  int

	outputLines    []string
	outputScroll   int
	outputFollow   bool
	commandRunning bool
	lastCommand    string
	lastSuccess    *bool

	libView       libraryView
	installedPkgs []pio.PioPackage
	searchResults []pio.PioPackage
	libSelected   int
	libLoading    bool
	searchLoading bool
	pkgOpRunning  bool

	devices            []pio.PioDevice
	deviceSelected     int
	devicesLoading     bool
	selectedDevicePort string

	serialLines   []string
	serialScroll  int
	serialFollow  bool
	serialPartial string
	serialSession *serial.Session
	serialActive  bool
	serialPort    string
	serialBaud    uint32

	uploadMonitor      uploadPhase
	uploadMonitorPort  string
	uploadOutputLines  []string
	uploadOutputScroll int

	wrap               bool
	portPickerItems    []portOption
	portPickerSelected int
	portPickerLoading  bool

	spinner spinner.Model

	searchInput textinput.Model
	serialInput textinput.Model
	portInput   textinput.Model
}

func NewModel(projectDir string, hasProject bool) *Model {
	m := &Model{
		projectDir:   projectDir,
		hasProject:   hasProject,
		outputFollow: true,
		serialFollow: true,
		wrap:         true,
		serialBaud:   115200,
		spinner: spinner.New(
			spinner.WithSpinner(spinner.MiniDot),
			spinner.WithStyle(theme.S(theme.Warn)),
		),
	}
	m.searchInput = newInput(" > ", 60)
	m.serialInput = newInput(" > ", 60)
	m.portInput = newInput("", 40)
	return m
}

func newInput(prompt string, width int) textinput.Model {
	ti := textinput.New()
	ti.Prompt = prompt
	ti.Width = width
	ti.Cursor.SetMode(cursor.CursorBlink)
	ti.PromptStyle = theme.S(theme.Dim)
	ti.TextStyle = theme.S(theme.Dim)
	ti.Cursor.TextStyle = theme.S(theme.FG)
	ti.Cursor.Style = theme.S(theme.FGBright)
	return ti
}

// SetProgram wires the running tea.Program so background goroutines can send
// messages to the UI.
func (m *Model) SetProgram(p *tea.Program) { m.program = p }

func (m *Model) sendMsg(msg tea.Msg) {
	if m.program != nil {
		m.program.Send(msg)
	}
}

// loadProject parses platformio.ini once at startup.
func (m *Model) loadProject() {
	if !m.hasProject {
		return
	}
	envs, err := pio.ParsePlatformioIni(filepath.Join(m.projectDir, "platformio.ini"))
	if err != nil {
		m.outputLines = append(m.outputLines, "Error parsing platformio.ini: "+err.Error())
		return
	}
	m.environments = envs
}

func (m *Model) busy() bool {
	return m.commandRunning || m.devicesLoading || m.libLoading || m.searchLoading ||
		m.portPickerLoading || m.uploadMonitor == uploadUploading
}

// ── Background work ─────────────────────────────────────────

func (m *Model) refreshDevices() {
	m.devicesLoading = true
	go func() {
		devs := pio.ListDevices()
		filtered := devs[:0]
		for _, d := range devs {
			if d.Description != "n/a" {
				filtered = append(filtered, d)
			}
		}
		m.sendMsg(devicesMsg(filtered))
	}()
}

func (m *Model) refreshInstalled() {
	m.libLoading = true
	dir := m.projectDir
	go func() {
		m.sendMsg(packagesMsg(pio.ListPackages(dir)))
	}()
}

func (m *Model) runSearch() {
	query := m.searchInput.Value()
	m.searchLoading = true
	go func() {
		m.sendMsg(searchedMsg(pio.SearchPackages(query)))
	}()
}

func (m *Model) onDevicesLoaded(devs []pio.PioDevice) {
	m.devicesLoading = false
	m.portPickerLoading = false
	m.devices = devs
	m.portPickerItems = m.portOptions(devs)
}

func (m *Model) onPackagesLoaded(pkgs []pio.PioPackage) {
	m.libLoading = false
	m.installedPkgs = m.installedPkgs[:0]
	for _, p := range pkgs {
		if p.Kind == "library" {
			m.installedPkgs = append(m.installedPkgs, p)
		}
	}
	m.libSelected = 0
}

func (m *Model) onPackagesSearched(pkgs []pio.PioPackage) {
	m.searchLoading = false
	m.searchResults = pkgs
	m.libSelected = 0
}

// ── Log buffers ─────────────────────────────────────────────

func (m *Model) pushOutput(line string) {
	m.outputLines = append(m.outputLines, line)
	if m.outputFollow {
		m.outputScroll = len(m.outputLines) - 1
	}
	m.outputLines = trimLog(m.outputLines, &m.outputScroll)

	if m.uploadMonitor == uploadUploading {
		m.uploadOutputLines = append(m.uploadOutputLines, line)
		m.uploadOutputScroll = len(m.uploadOutputLines) - 1
		m.uploadOutputLines = trimLog(m.uploadOutputLines, &m.uploadOutputScroll)
	}
}

func (m *Model) pushSerialLine(line string) {
	if !m.serialActive {
		return
	}
	m.serialLines = append(m.serialLines, line)
	m.serialPartial = ""
	if m.serialFollow {
		m.serialScroll = len(m.serialLines) - 1
	}
	m.serialLines = trimLog(m.serialLines, &m.serialScroll)
}

func (m *Model) pushSerialPartial(text string) {
	if !m.serialActive {
		return
	}
	m.serialPartial = text
}

func (m *Model) commandFinished(success bool) {
	m.commandRunning = false
	m.lastSuccess = new(success)
	status := "FAILED"
	if success {
		status = "SUCCESS"
	}
	m.outputLines = append(m.outputLines, "== "+status+" ==")
	if m.outputFollow {
		m.outputScroll = len(m.outputLines) - 1
	}

	if m.uploadMonitor == uploadUploading {
		m.uploadOutputLines = append(m.uploadOutputLines, "== "+status+" ==")
		m.uploadOutputScroll = len(m.uploadOutputLines) - 1
		if success {
			m.uploadMonitor = uploadMonitoring
			m.startSerialWithPort(m.uploadMonitorPort)
		} else {
			m.uploadMonitor = uploadNone
		}
	}

	if m.pkgOpRunning {
		m.pkgOpRunning = false
		if success && m.hasProject {
			m.installedPkgs = nil
			m.refreshInstalled()
		}
	}
}

// onSerialClosed handles the port dropping on its own. This is not a command
// result, so it must not disturb commandRunning.
func (m *Model) onSerialClosed() {
	if m.serialSession == nil && !m.serialActive {
		return
	}
	m.serialSession = nil
	m.serialActive = false
	m.mode = modeNormal

	if m.uploadMonitor == uploadMonitoring {
		m.uploadMonitor = uploadNone
		m.serialLines = append(m.serialLines, "-- Serial disconnected --")
	} else if m.uploadMonitor == uploadNone {
		m.serialLines = append(m.serialLines, "-- Serial disconnected --")
	}
}

// ── Status bar ──────────────────────────────────────────────

func (m *Model) statusText() string {
	if m.uploadMonitor != uploadNone {
		port := m.uploadMonitorPort
		if port == "" {
			port = "auto"
		}
		env := "?"
		if m.selectedEnv < len(m.environments) {
			env = m.environments[m.selectedEnv].Name
		}
		if m.uploadMonitor == uploadUploading {
			return "Uploading " + env + " -> " + port + " (auto-open monitor after)"
		}
		return "Monitoring " + port + " - upload complete"
	}
	if m.commandRunning {
		return "Running: " + m.lastCommand
	}
	if m.serialActive {
		return "Serial monitor active"
	}
	if m.lastSuccess != nil {
		icon := "ERR"
		if *m.lastSuccess {
			icon = "OK"
		}
		return icon + " " + m.lastCommand
	}
	if m.hasProject {
		return "Ready · " + m.projectDir
	}
	return "No platformio.ini found. Pass project path as argument."
}
