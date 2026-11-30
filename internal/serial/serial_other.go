//go:build !linux

package serial

import (
	"errors"

	tea "github.com/charmbracelet/bubbletea"
)

type Session struct{}

func (s *Session) WriteLine(string) bool { return false }
func (s *Session) Stop()                 {}

func SpawnMonitor(string, uint32, func(tea.Msg)) (*Session, error) {
	return nil, errors.New("serial monitor requires Linux")
}
