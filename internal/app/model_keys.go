package app

import (
	"strconv"
	"strings"

	"github.com/charmbracelet/bubbles/cursor"
	"github.com/charmbracelet/bubbles/spinner"
	tea "github.com/charmbracelet/bubbletea"

	"pio-tui/internal/pio"
	"pio-tui/internal/serial"
	"pio-tui/internal/theme"
)

// ── Update ──────────────────────────────────────────────────

func (m *Model) Init() tea.Cmd {
	m.loadProject()
	m.onTabEnter()
	return nil
}

func (m *Model) Update(msg tea.Msg) (tea.Model, tea.Cmd) {
	wasBusy := m.busy()
	var cmd tea.Cmd

	switch msg := msg.(type) {
	case tea.KeyMsg:
		m, cmd = m.handleKey(msg)
	case tea.WindowSizeMsg:
		m.width, m.height = msg.Width, msg.Height
		cw := m.contentWidth()
		if cw < 10 {
			cw = 10
		}
		m.searchInput.Width = cw - 6
		m.serialInput.Width = cw - 6
		m.portInput.Width = 40
	case pio.CommandOutputMsg:
		m.pushOutput(msg.Line)
	case pio.CommandDoneMsg:
		m.commandFinished(msg.Success)
	case serial.LineMsg:
		m.pushSerialLine(string(msg))
	case serial.PartialMsg:
		m.pushSerialPartial(string(msg))
	case serial.ClosedMsg:
		m.onSerialClosed()
	case devicesMsg:
		m.onDevicesLoaded([]pio.PioDevice(msg))
	case packagesMsg:
		m.onPackagesLoaded([]pio.PioPackage(msg))
	case searchedMsg:
		m.onPackagesSearched([]pio.PioPackage(msg))
	case spinner.TickMsg:
		if m.busy() {
			m.spinner, cmd = m.spinner.Update(msg)
		}
		return m, cmd
	case cursor.BlinkMsg:
		cmd = m.updateInputs(msg)
		return m, cmd
	}

	// Any other message (including the unexported initial blink) still
	// reaches the inputs; blurred inputs ignore everything.
	if _, isKey := msg.(tea.KeyMsg); !isKey {
		if _, isSpin := msg.(spinner.TickMsg); !isSpin {
			cmd = m.updateInputs(msg)
			return m, cmd
		}
	}

	// Start the animation ticker when work begins; ticks are dropped while
	// idle so nothing runs in the background.
	if !wasBusy && m.busy() {
		cmd = tea.Batch(cmd, m.spinner.Tick)
	}
	return m, cmd
}

func (m *Model) updateInputs(msg tea.Msg) tea.Cmd {
	var cmds []tea.Cmd
	var c tea.Cmd
	m.searchInput, c = m.searchInput.Update(msg)
	cmds = append(cmds, c)
	m.serialInput, c = m.serialInput.Update(msg)
	cmds = append(cmds, c)
	m.portInput, c = m.portInput.Update(msg)
	cmds = append(cmds, c)
	return tea.Batch(cmds...)
}

// Sidebar layout thresholds shared with the ui package.
const (
	SidebarMinWidth = 96
	SidebarWidth    = 22
)

// contentWidth is the inner width of the content panel.
func (m *Model) contentWidth() int {
	w := m.width
	if w >= SidebarMinWidth {
		w -= SidebarWidth
	}
	return w - 4
}

// ── Key handling ────────────────────────────────────────────

func (m *Model) handleKey(msg tea.KeyMsg) (*Model, tea.Cmd) {
	key := msg.String()

	// Ctrl-C always stops the monitor or quits; it does not kill a build.
	if key == "ctrl+c" {
		if m.commandRunning || m.serialActive {
			m.stopSerial()
			m.commandRunning = false
			return m, nil
		}
		m.stopSerial()
		return m, tea.Quit
	}

	switch m.mode {
	case modePortInput:
		return m.handlePortInputKey(msg, key)
	}

	if m.popup != popupNone {
		return m.handlePopupKey(key)
	}

	switch m.mode {
	case modeSearch:
		return m.handleSearchKey(msg, key)
	case modeSerialInput:
		return m.handleSerialKey(msg, key)
	}
	return m.handleNormalKey(msg, key)
}

func (m *Model) handleNormalKey(msg tea.KeyMsg, key string) (*Model, tea.Cmd) {
	switch key {
	case "q":
		if m.serialActive {
			m.stopSerial()
		} else {
			m.stopSerial()
			return m, tea.Quit
		}
		return m, nil
	case "tab":
		m.switchTab(allTabs[(m.tab.index()+1)%len(allTabs)])
		return m, nil
	case "shift+tab":
		idx := m.tab.index()
		if idx == 0 {
			idx = len(allTabs) - 1
		} else {
			idx--
		}
		m.switchTab(allTabs[idx])
		return m, nil
	case "1", "2", "3", "4", "5":
		m.switchTab(allTabs[int(key[0]-'1')])
		return m, nil
	}
	switch m.tab {
	case tabProject:
		m.handleProjectKey(key)
		return m, nil
	case tabOutput:
		m.handleOutputKey(key)
		return m, nil
	case tabLibrary:
		return m, m.handleLibraryKey(key)
	case tabDevices:
		m.handleDevicesKey(key)
		return m, nil
	case tabSerial:
		return m, m.handleSerialTabKey(key)
	}
	return m, nil
}

func (m *Model) switchTab(t tab) {
	m.tab = t
	m.onTabEnter()
}

func (m *Model) onTabEnter() {
	switch m.tab {
	case tabDevices:
		m.refreshDevices()
	case tabLibrary:
		if len(m.installedPkgs) == 0 && m.hasProject && !m.libLoading {
			m.refreshInstalled()
		}
	}
}

// handleProjectAction runs Build/Upload/Upload+Monitor/Clean. Available from
// any view so the user never walks back to the Project tab. Reports whether
// the key was a project action.
func (m *Model) handleProjectAction(key string) bool {
	if !m.hasProject || len(m.environments) == 0 {
		return false
	}
	switch key {
	case "b":
		m.prepareCommandStart()
		m.runPio([]string{"run"})
		return true
	case "u":
		m.prepareCommandStart()
		m.openPortPicker(popupPortPicker)
		return true
	case "U":
		m.prepareCommandStart()
		m.openPortPicker(popupPortPickerUploadMonitor)
		return true
	case "x":
		m.prepareCommandStart()
		m.runPio([]string{"run", "-t", "clean"})
		return true
	}
	return false
}

// prepareCommandStart frees the serial port before a flash/upload and drops
// out of the monitor split view. A build alone leaves any monitor running.
func (m *Model) prepareCommandStart() {
	if m.serialSession != nil {
		m.stopSerial()
	}
	m.uploadMonitor = uploadNone
}

func (m *Model) handleProjectKey(key string) {
	if !m.hasProject || m.commandRunning {
		return
	}
	switch key {
	case "up", "k":
		if m.selectedEnv > 0 {
			m.selectedEnv--
		}
	case "down", "j":
		if len(m.environments) > 0 && m.selectedEnv < len(m.environments)-1 {
			m.selectedEnv++
		}
	case "m":
		m.startSerial()
	default:
		m.handleProjectAction(key)
	}
}

func (m *Model) runPio(baseArgs []string) {
	if len(m.environments) == 0 {
		return
	}
	envName := m.environments[m.selectedEnv].Name
	args := append(append([]string{}, baseArgs...), "-e", envName)

	var label string
	switch {
	case equalArgs(baseArgs, []string{"run"}):
		label = "Build (" + envName + ")"
	case equalArgs(baseArgs, []string{"run", "-t", "upload"}):
		label = "Upload (" + envName + ")"
	case equalArgs(baseArgs, []string{"run", "-t", "clean"}):
		label = "Clean (" + envName + ")"
	default:
		label = "pio " + strings.Join(baseArgs, " ")
	}

	m.outputLines = []string{"── " + label + " ──"}
	m.outputScroll = 0
	m.outputFollow = true
	m.commandRunning = true
	m.lastCommand = label
	m.lastSuccess = nil
	m.tab = tabOutput

	m.spawnPio(args)
}

func equalArgs(a, b []string) bool {
	if len(a) != len(b) {
		return false
	}
	for i := range a {
		if a[i] != b[i] {
			return false
		}
	}
	return true
}

func (m *Model) spawnPio(args []string) {
	pioBin := pio.FindPio()
	dir := m.projectDir
	send := m.sendMsg
	go func() {
		err := pio.RunStreamed(pioBin, args, dir, send)
		send(pio.CommandDoneMsg{Success: err == nil})
	}()
}

func (m *Model) openPortPicker(kind popup) {
	if len(m.environments) == 0 || m.commandRunning {
		return
	}
	m.popup = kind
	m.portPickerSelected = 0
	m.portInput.SetValue("")
	m.portPickerItems = m.portOptions(nil)
	m.refreshDevices()
	m.portPickerLoading = m.devicesLoading
}

// portOptions builds the picker list; devices adds detected ports.
func (m *Model) portOptions(devices []pio.PioDevice) []portOption {
	opts := []portOption{{
		label: "Auto (detect)",
		value: "",
	}}
	if m.selectedEnv < len(m.environments) {
		if p := m.environments[m.selectedEnv].UploadPort; p != nil {
			opts = append(opts, portOption{
				label:   *p + "  (from platformio.ini)",
				value:   *p,
				fromINI: true,
			})
		}
	}
	for _, dev := range devices {
		dup := false
		for _, o := range opts {
			if o.value == dev.Port {
				dup = true
				break
			}
		}
		if dup {
			continue
		}
		label := dev.Port
		if dev.Description != "" && dev.Description != "n/a" {
			label = dev.Port + "  " + dev.Description
		}
		opts = append(opts, portOption{label: label, value: dev.Port})
	}
	opts = append(opts, portOption{label: "Type a port...", typePrompt: true})
	return opts
}

func (m *Model) handlePopupKey(key string) (*Model, tea.Cmd) {
	switch m.popup {
	case popupPortPicker, popupPortPickerUploadMonitor:
		return m.handlePortPickerKey(key)
	}
	return m, nil
}

func (m *Model) handlePortPickerKey(key string) (*Model, tea.Cmd) {
	switch key {
	case "esc", "q":
		m.popup = popupNone
		m.portInput.SetValue("")
	case "up", "k":
		if m.portPickerSelected > 0 {
			m.portPickerSelected--
		}
	case "down", "j":
		if len(m.portPickerItems) > 0 && m.portPickerSelected < len(m.portPickerItems)-1 {
			m.portPickerSelected++
		}
	case "p", "/":
		m.portInput.SetValue("")
		m.mode = modePortInput
		return m, m.portInput.Focus()
	case "enter":
		if m.portPickerSelected >= len(m.portPickerItems) {
			return m, nil
		}
		opt := m.portPickerItems[m.portPickerSelected]
		if opt.typePrompt {
			m.portInput.SetValue("")
			m.mode = modePortInput
			return m, m.portInput.Focus()
		}
		mode := m.popup
		m.popup = popupNone
		if mode == popupPortPickerUploadMonitor {
			m.uploadAndMonitor(opt.value)
		} else {
			m.uploadWithPort(opt.value)
		}
	}
	return m, nil
}

func (m *Model) handlePortInputKey(msg tea.KeyMsg, key string) (*Model, tea.Cmd) {
	switch key {
	case "esc":
		m.mode = modeNormal
		m.portInput.SetValue("")
	case "enter":
		typed := strings.TrimSpace(m.portInput.Value())
		m.mode = modeNormal
		m.portInput.SetValue("")
		if typed == "" {
			return m, nil
		}
		mode := m.popup
		m.popup = popupNone
		if mode == popupPortPickerUploadMonitor {
			m.uploadAndMonitor(typed)
		} else {
			m.uploadWithPort(typed)
		}
	default:
		var cmd tea.Cmd
		m.portInput, cmd = m.portInput.Update(msg)
		return m, cmd
	}
	return m, nil
}

func (m *Model) uploadWithPort(port string) {
	if len(m.environments) == 0 {
		return
	}
	envName := m.environments[m.selectedEnv].Name
	portLabel := port
	if port == "" {
		portLabel = "auto"
	}
	label := "Upload (" + envName + ") -> " + portLabel

	m.outputLines = []string{"-- " + label + " --"}
	m.outputScroll = 0
	m.outputFollow = true
	m.commandRunning = true
	m.lastCommand = label
	m.lastSuccess = nil
	m.tab = tabOutput

	m.spawnPio(uploadArgs(envName, port))
}

// uploadAndMonitor flashes the board, then starts the monitor on success.
func (m *Model) uploadAndMonitor(port string) {
	if len(m.environments) == 0 {
		return
	}
	envName := m.environments[m.selectedEnv].Name
	portLabel := port
	if port == "" {
		portLabel = "auto"
	}
	label := "Upload+Monitor (" + envName + ") -> " + portLabel

	m.uploadMonitor = uploadUploading
	m.uploadMonitorPort = port
	m.uploadOutputLines = []string{"-- " + label + " --"}
	m.uploadOutputScroll = 0

	m.outputLines = []string{"-- " + label + " --"}
	m.outputScroll = 0
	m.outputFollow = true
	m.commandRunning = true
	m.lastCommand = label
	m.lastSuccess = nil
	m.tab = tabSerial

	m.spawnPio(uploadArgs(envName, port))
}

// ── Output tab ──────────────────────────────────────────────

func (m *Model) handleOutputKey(key string) {
	switch key {
	case "b", "u", "U", "x":
		if !m.commandRunning {
			m.handleProjectAction(key)
		}
	case "w":
		m.wrap = !m.wrap
	case "up", "k":
		m.outputFollow = false
		if m.outputScroll > 0 {
			m.outputScroll--
		}
	case "down", "j":
		max := len(m.outputLines) - 1
		if m.outputScroll < max {
			m.outputScroll++
		}
		m.outputFollow = m.outputScroll >= max
	case "home", "g":
		m.outputFollow = false
		m.outputScroll = 0
	case "end", "G":
		m.outputFollow = true
		m.outputScroll = len(m.outputLines) - 1
	}
}

// ── Library tab ─────────────────────────────────────────────

func (m *Model) handleLibraryKey(key string) tea.Cmd {
	switch key {
	case "/":
		m.mode = modeSearch
		m.libView = libSearch
		m.searchInput.SetValue("")
		m.searchResults = nil
		m.libSelected = 0
		m.searchInput.TextStyle = theme.S(theme.FGBright)
		return m.searchInput.Focus()
	case "r":
		m.refreshInstalled()
		m.libView = libInstalled
		m.libSelected = 0
	case "i":
		if m.libView == libSearch && len(m.searchResults) > 0 {
			name := m.searchResults[m.libSelected].Name
			m.outputLines = []string{"-- Installing " + name + " --"}
			m.commandRunning = true
			m.pkgOpRunning = true
			m.tab = tabOutput
			dir := m.projectDir
			send := m.sendMsg
			go func() {
				err := pio.RunPkg(true, name, dir, send)
				send(pio.CommandDoneMsg{Success: err == nil})
			}()
		}
	case "d", "delete":
		if m.libView == libInstalled && len(m.installedPkgs) > 0 {
			name := m.installedPkgs[m.libSelected].Name
			m.outputLines = []string{"-- Uninstalling " + name + " --"}
			m.commandRunning = true
			m.pkgOpRunning = true
			m.tab = tabOutput
			dir := m.projectDir
			send := m.sendMsg
			go func() {
				err := pio.RunPkg(false, name, dir, send)
				send(pio.CommandDoneMsg{Success: err == nil})
			}()
		}
	case "up", "k":
		if m.libSelected > 0 {
			m.libSelected--
		}
	case "down", "j":
		var max int
		if m.libView == libInstalled {
			max = len(m.installedPkgs)
		} else {
			max = len(m.searchResults)
		}
		if max > 0 && m.libSelected < max-1 {
			m.libSelected++
		}
	case "esc":
		m.libView = libInstalled
		m.libSelected = 0
	}
	return nil
}

func (m *Model) handleSearchKey(msg tea.KeyMsg, key string) (*Model, tea.Cmd) {
	switch key {
	case "esc":
		m.mode = modeNormal
		m.searchInput.Blur()
		m.searchInput.TextStyle = theme.S(theme.Dim)
	case "enter":
		m.mode = modeNormal
		m.searchInput.Blur()
		m.searchInput.TextStyle = theme.S(theme.Dim)
		if m.searchInput.Value() != "" {
			m.runSearch()
		}
	default:
		var cmd tea.Cmd
		m.searchInput, cmd = m.searchInput.Update(msg)
		return m, cmd
	}
	return m, nil
}

// ── Devices tab ─────────────────────────────────────────────

func (m *Model) handleDevicesKey(key string) {
	switch key {
	case "up", "k":
		if m.deviceSelected > 0 {
			m.deviceSelected--
		}
	case "down", "j":
		if len(m.devices) > 0 && m.deviceSelected < len(m.devices)-1 {
			m.deviceSelected++
		}
	case "r":
		m.refreshDevices()
		m.deviceSelected = 0
	case "enter":
		if m.deviceSelected < len(m.devices) {
			m.selectedDevicePort = m.devices[m.deviceSelected].Port
			m.tab = tabSerial
		}
	}
}

// ── Serial tab ──────────────────────────────────────────────

func (m *Model) handleSerialTabKey(key string) tea.Cmd {
	switch key {
	case "m":
		if !m.serialActive && m.uploadMonitor == uploadNone {
			m.startSerial()
		}
	case "s":
		if m.serialActive {
			m.stopSerial()
		}
	case "i":
		if m.serialActive {
			m.mode = modeSerialInput
			m.serialInput.TextStyle = theme.S(theme.FGBright)
			return m.serialInput.Focus()
		}
	case "esc":
		if m.uploadMonitor != uploadNone {
			m.uploadMonitor = uploadNone
			m.uploadMonitorPort = ""
			if m.serialSession != nil {
				m.stopSerial()
			}
		}
	case "b", "u", "U":
		if !m.commandRunning {
			m.handleProjectAction(key)
		}
	case "x":
		if !m.commandRunning {
			m.handleProjectAction(key)
		}
	case "w":
		m.wrap = !m.wrap
	case "up", "k":
		m.serialFollow = false
		if m.serialScroll > 0 {
			m.serialScroll--
		}
	case "down", "j":
		max := len(m.serialLines) - 1
		if m.serialScroll < max {
			m.serialScroll++
		}
		m.serialFollow = m.serialScroll >= max
	case "home", "g":
		m.serialFollow = false
		m.serialScroll = 0
	case "end", "G":
		m.serialFollow = true
		m.serialScroll = len(m.serialLines) - 1
	}
	return nil
}

func (m *Model) handleSerialKey(msg tea.KeyMsg, key string) (*Model, tea.Cmd) {
	switch key {
	case "esc":
		m.mode = modeNormal
		m.serialInput.Blur()
		m.serialInput.TextStyle = theme.S(theme.Dim)
	case "enter":
		if m.serialSession != nil {
			m.serialSession.WriteLine(m.serialInput.Value())
		}
		m.serialInput.SetValue("")
	default:
		var cmd tea.Cmd
		m.serialInput, cmd = m.serialInput.Update(msg)
		return m, cmd
	}
	return m, nil
}

// ── Serial session lifecycle ────────────────────────────────

func (m *Model) startSerial() {
	m.startSerialWithPort(m.selectedDevicePort)
}

func (m *Model) startSerialWithPort(explicitPort string) {
	if len(m.environments) == 0 {
		return
	}
	env := m.environments[m.selectedEnv]
	port := explicitPort
	if port == "" {
		port = pio.DerefOr(env.UploadPort, "")
	}
	if port == "" && len(m.devices) > 0 {
		port = m.devices[0].Port
	}
	if port == "" {
		port = "/dev/ttyUSB0"
	}
	baud := uint32(115200)
	if env.MonitorSpeed != nil {
		baud = *env.MonitorSpeed
	}

	m.serialLines = []string{"-- Connecting to " + port + " @ " + strconv.Itoa(int(baud)) + " --"}
	m.serialScroll = 0
	m.serialFollow = true
	m.serialActive = true
	m.serialPort = port
	m.serialBaud = baud

	// Only switch tab for a standalone monitor, not the split view.
	if m.uploadMonitor == uploadNone {
		m.tab = tabSerial
	}

	sess, err := serial.SpawnMonitor(port, baud, m.sendMsg)
	if err != nil {
		m.serialActive = false
		m.serialLines = append(m.serialLines, "-- Failed to open "+port+": "+err.Error()+" --")
		if m.uploadMonitor != uploadNone {
			m.uploadMonitor = uploadNone
		}
		return
	}
	m.serialSession = sess
}

func (m *Model) stopSerial() {
	if m.serialSession != nil {
		m.serialSession.Stop()
		m.serialSession = nil
	}
	m.serialActive = false
	m.uploadMonitor = uploadNone
}
