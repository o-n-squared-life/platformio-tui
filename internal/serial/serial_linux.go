//go:build linux

package serial

import (
	"errors"
	"strings"
	"sync"
	"time"

	tea "github.com/charmbracelet/bubbletea"
	"golang.org/x/sys/unix"
)

// Messages delivered by the monitor goroutines.
type (
	// LineMsg is a complete line received from the device.
	LineMsg string
	// PartialMsg is input received without its terminator yet.
	PartialMsg string
	// ClosedMsg reports the port dropping on its own.
	ClosedMsg struct{}
)

// Session is a handle to a live serial monitor.
type Session struct {
	fd       int
	writeCh  chan string
	stopCh   chan struct{}
	stopOnce sync.Once
}

// WriteLine queues a line (newline appended) for the device.
func (s *Session) WriteLine(line string) bool {
	select {
	case <-s.stopCh:
		return false
	default:
	}
	select {
	case s.writeCh <- line:
		return true
	case <-s.stopCh:
		return false
	}
}

// Stop closes the port; the reader exits within ~100ms.
func (s *Session) Stop() {
	s.stopOnce.Do(func() { close(s.stopCh) })
}

var baudMap = map[uint32]uint32{
	1200:   unix.B1200,
	2400:   unix.B2400,
	4800:   unix.B4800,
	9600:   unix.B9600,
	19200:  unix.B19200,
	38400:  unix.B38400,
	57600:  unix.B57600,
	115200: unix.B115200,
	230400: unix.B230400,
	460800: unix.B460800,
	921600: unix.B921600,
}

// openSerial opens a tty in raw mode at the given baud rate, non-blocking.
func openSerial(port string, baud uint32) (int, error) {
	speed, ok := baudMap[baud]
	if !ok {
		return -1, errors.New("unsupported baud rate")
	}
	fd, err := unix.Open(port, unix.O_RDWR|unix.O_NOCTTY|unix.O_NONBLOCK, 0)
	if err != nil {
		return -1, err
	}
	tio, err := unix.IoctlGetTermios(fd, unix.TCGETS)
	if err != nil {
		unix.Close(fd)
		return -1, err
	}
	// cfmakeraw
	tio.Iflag &^= unix.IGNBRK | unix.BRKINT | unix.PARMRK | unix.ISTRIP |
		unix.INLCR | unix.IGNCR | unix.ICRNL | unix.IXON
	tio.Oflag &^= unix.OPOST
	tio.Lflag &^= unix.ECHO | unix.ECHONL | unix.ICANON | unix.ISIG | unix.IEXTEN
	tio.Cflag &^= unix.CSIZE | unix.PARENB | unix.CSTOPB
	tio.Cflag |= unix.CS8 | unix.CLOCAL | unix.CREAD
	tio.Cc[unix.VMIN] = 0
	tio.Cc[unix.VTIME] = 0
	tio.Cflag &^= unix.CBAUD
	tio.Cflag |= speed
	tio.Ispeed = speed
	tio.Ospeed = speed
	if err := unix.IoctlSetTermios(fd, unix.TCSETS, tio); err != nil {
		unix.Close(fd)
		return -1, err
	}
	return fd, nil
}

// SpawnMonitor opens the port and starts reader/writer goroutines.
// Lines and partial input arrive as serialLineMsg / serialPartialMsg;
// an unrequested drop reports serialClosedMsg.
func SpawnMonitor(port string, baud uint32, send func(tea.Msg)) (*Session, error) {
	fd, err := openSerial(port, baud)
	if err != nil {
		return nil, err
	}
	s := &Session{
		fd:      fd,
		writeCh: make(chan string, 64),
		stopCh:  make(chan struct{}),
	}

	// Reader: poll the fd, split incoming bytes into lines.
	go func() {
		buf := make([]byte, 2048)
		var pending strings.Builder
		stopped := false
		portDropped := false
		for {
			select {
			case <-s.stopCh:
				stopped = true
			default:
			}
			if stopped {
				break
			}
			fds := []unix.PollFd{{Fd: int32(s.fd), Events: unix.POLLIN}}
			// A 100ms timeout is not the source of latency: the read happens
			// as soon as poll reports readable.
			n, perr := unix.Poll(fds, 100)
			if perr != nil && !errors.Is(perr, unix.EINTR) {
				portDropped = true
				break
			}
			if n > 0 && fds[0].Revents&unix.POLLIN != 0 {
				rn, rerr := unix.Read(s.fd, buf)
				if rn > 0 {
					pending.Write(buf[:rn])
					data := pending.String()
					for {
						idx := strings.IndexByte(data, '\n')
						if idx < 0 {
							break
						}
						line := strings.TrimRight(data[:idx+1], "\r\n")
						data = data[idx+1:]
						send(LineMsg(line))
					}
					pending.Reset()
					// Publish the incomplete tail right away: progress bars
					// and partial JSON should show up immediately.
					pending.WriteString(data)
					if data != "" {
						send(PartialMsg(data))
					}
				} else if rn < 0 {
					if !errors.Is(rerr, unix.EAGAIN) && !errors.Is(rerr, unix.EWOULDBLOCK) && !errors.Is(rerr, unix.EINTR) {
						portDropped = true
						break
					}
				}
			}
			if fds[0].Revents&(unix.POLLHUP|unix.POLLERR) != 0 {
				portDropped = true
				break
			}
		}
		unix.Close(s.fd)
		// Only report a disconnect if the port dropped on its own.
		if !stopped && portDropped {
			send(ClosedMsg{})
		}
	}()

	// Writer: send UI lines to the device.
	go func() {
		for {
			select {
			case line := <-s.writeCh:
				data := []byte(line + "\n")
				off := 0
				for off < len(data) {
					n, err := unix.Write(s.fd, data[off:])
					if n > 0 {
						off += n
						continue
					}
					if errors.Is(err, unix.EAGAIN) {
						time.Sleep(5 * time.Millisecond)
						continue
					}
					return
				}
			case <-s.stopCh:
				return
			}
		}
	}()

	return s, nil
}
