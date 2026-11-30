package pio

// Package pio wraps the PlatformIO CLI: ini parsing, streamed commands,
// device and package listing.
import (
	"bufio"
	"encoding/json"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"strconv"
	"strings"

	tea "github.com/charmbracelet/bubbletea"
)

// PioEnv is one [env:name] section of platformio.ini.
type PioEnv struct {
	Name         string
	Board        *string
	Framework    *string
	Platform     *string
	MonitorSpeed *uint32
	UploadPort   *string
}

// PioDevice is a board reported by `pio device list`.
type PioDevice struct {
	Port        string `json:"port"`
	Description string `json:"description"`
	HwID        string `json:"hwid"`
}

// Messages delivered from background work. They are declared here because
// pio owns the goroutines that produce them.
type (
	// CommandOutputMsg is one streamed stdout/stderr line of a pio command.
	CommandOutputMsg struct{ Line string }
	// CommandDoneMsg reports the exit status of a pio command.
	CommandDoneMsg struct{ Success bool }
)

// PioPackage is a platform or library from `pio pkg list` / `pkg search`.
type PioPackage struct {
	Name    string
	Version string
	Kind    string // "library", "platform", "tool"
}

func strPtr(s string) *string { return new(s) }
func u32Ptr(v uint32) *uint32 { return new(v) }
func DerefOr(s *string, def string) string {
	if s == nil {
		return def
	}
	return *s
}

// parsePlatformioIni reads the environments from a platformio.ini.
// `extends` and the global [env] section are not resolved.
func ParsePlatformioIni(path string) ([]PioEnv, error) {
	data, err := os.ReadFile(path)
	if err != nil {
		return nil, err
	}
	var envs []PioEnv
	var current *PioEnv

	for _, raw := range strings.Split(string(data), "\n") {
		line := strings.TrimSpace(raw)
		if line == "" || strings.HasPrefix(line, ";") || strings.HasPrefix(line, "#") {
			continue
		}
		if strings.HasPrefix(line, "[") && strings.HasSuffix(line, "]") {
			if current != nil {
				envs = append(envs, *current)
				current = nil
			}
			if name, ok := strings.CutPrefix(line, "[env:"); ok && strings.HasSuffix(name, "]") {
				current = &PioEnv{Name: strings.TrimSuffix(name, "]")}
			}
			continue
		}
		if current == nil {
			continue
		}
		key, val, found := strings.Cut(line, "=")
		if !found {
			continue
		}
		key = strings.TrimSpace(key)
		val = strings.TrimSpace(val)
		switch key {
		case "board":
			current.Board = strPtr(val)
		case "framework":
			current.Framework = strPtr(val)
		case "platform":
			current.Platform = strPtr(val)
		case "monitor_speed":
			if v, err := strconv.ParseUint(val, 10, 32); err == nil {
				current.MonitorSpeed = u32Ptr(uint32(v))
			}
		case "upload_port":
			current.UploadPort = strPtr(val)
		}
	}
	if current != nil {
		envs = append(envs, *current)
	}
	return envs, nil
}

// findPio locates the pio binary: the standard penv path first, then PATH.
func FindPio() string {
	home, err := os.UserHomeDir()
	if err == nil {
		penv := filepath.Join(home, ".platformio", "penv", "bin", "pio")
		if _, err := os.Stat(penv); err == nil {
			return penv
		}
	}
	return "pio"
}

// runStreamed runs a pio command, streaming each stdout/stderr line as a
// commandOutputMsg. Returns an error when the command fails.
func RunStreamed(pio string, args []string, dir string, send func(tea.Msg)) error {
	cmd := exec.Command(pio, args...)
	cmd.Dir = dir
	stdout, err := cmd.StdoutPipe()
	if err != nil {
		return err
	}
	stderr, err := cmd.StderrPipe()
	if err != nil {
		return err
	}
	if err := cmd.Start(); err != nil {
		return err
	}

	done := make(chan struct{}, 2)
	stream := func(r io.Reader) {
		sc := bufio.NewScanner(r)
		sc.Buffer(make([]byte, 64*1024), 1024*1024)
		for sc.Scan() {
			send(CommandOutputMsg{Line: sc.Text()})
		}
		done <- struct{}{}
	}
	go stream(stdout)
	go stream(stderr)
	<-done
	<-done

	return cmd.Wait()
}

// listDevices returns boards reported by `pio device list`.
func ListDevices() []PioDevice {
	out, err := exec.Command(FindPio(), "device", "list", "--json-output").Output()
	if err != nil {
		return nil
	}
	var devs []PioDevice
	if err := json.Unmarshal(out, &devs); err != nil {
		return nil
	}
	return devs
}

// listPackages parses `pio pkg list` tree output.
func ListPackages(dir string) []PioPackage {
	cmd := exec.Command(FindPio(), "pkg", "list")
	cmd.Dir = dir
	out, err := cmd.Output()
	if err != nil {
		return nil
	}
	return parsePkgList(string(out))
}

func parsePkgList(text string) []PioPackage {
	var pkgs []PioPackage
	kind := ""
	for _, raw := range strings.Split(text, "\n") {
		line := strings.TrimSpace(raw)
		if strings.HasPrefix(line, "Platform ") {
			kind = "platform"
		} else if strings.HasPrefix(line, "Libraries") {
			kind = "library"
		}
		rest, found := cutAny(line, "├── ", "└── ", "│   ├── ", "│   └── ")
		if !found {
			continue
		}
		name, after, found := strings.Cut(rest, " @ ")
		if !found {
			continue
		}
		version := ""
		if fields := strings.Fields(after); len(fields) > 0 {
			version = fields[0]
		}
		pkgs = append(pkgs, PioPackage{Name: name, Version: version, Kind: kind})
	}
	return pkgs
}

func cutAny(s string, prefixes ...string) (string, bool) {
	for _, p := range prefixes {
		if rest, ok := strings.CutPrefix(s, p); ok {
			return rest, true
		}
	}
	return s, false
}

// searchPackages queries the PlatformIO registry.
func SearchPackages(query string) []PioPackage {
	if query == "" {
		return nil
	}
	out, err := exec.Command(FindPio(), "pkg", "search", query).Output()
	if err != nil {
		return nil
	}
	return parsePkgSearch(string(out))
}

func parsePkgSearch(text string) []PioPackage {
	var pkgs []PioPackage
	lines := strings.Split(text, "\n")
	i := 0
	if len(lines) > 0 && strings.HasPrefix(lines[0], "Found ") {
		i++
		if i < len(lines) && strings.TrimSpace(lines[i]) == "" {
			i++
		}
	}
	for i < len(lines) {
		name := strings.TrimSpace(lines[i])
		i++
		if name == "" {
			continue
		}
		if i >= len(lines) {
			break
		}
		meta := strings.TrimSpace(lines[i])
		i++
		version := ""
		if parts := strings.Split(meta, "•"); len(parts) >= 2 {
			version = strings.TrimSpace(parts[1])
		}
		// Consume the description line when present.
		if i < len(lines) {
			desc := strings.TrimSpace(lines[i])
			if desc != "" && !strings.Contains(desc, "/") {
				i++
			}
		}
		pkgs = append(pkgs, PioPackage{Name: name, Version: version, Kind: "library"})
	}
	return pkgs
}

// runPkg runs `pio pkg install/uninstall -l name` with streamed output.
func RunPkg(install bool, name, dir string, send func(tea.Msg)) error {
	verb := "uninstall"
	if install {
		verb = "install"
	}
	return RunStreamed(FindPio(), []string{"pkg", verb, "-l", name}, dir, send)
}
