//go:build android && cmfa

package main

import (
	"fmt"
	"os"
	"strings"
	"syscall"

	"github.com/metacubex/mihomo/component/dialer"
)

const (
	qzyriumProtectEnv       = "QZYRIUM_PROTECT_SOCK"
	qzyriumProtectOpProtect = byte(1)
	qzyriumProtectOpHello   = byte(2)
)

func init() {
	sockPath := strings.TrimSpace(os.Getenv(qzyriumProtectEnv))
	if sockPath == "" {
		return
	}

	dialer.DefaultSocketHook = func(network, address string, conn syscall.RawConn) error {
		var protectErr error
		ctrlErr := conn.Control(func(fd uintptr) {
			protectErr = qzyriumProtectRequest(sockPath, qzyriumProtectOpProtect, int(fd))
		})
		if ctrlErr != nil {
			return ctrlErr
		}
		return protectErr
	}

	// Best-effort initial handshake so QzyriumVpnService can verify the hook is active.
	if err := qzyriumProtectRequest(sockPath, qzyriumProtectOpHello, -1); err != nil {
		fmt.Fprintf(os.Stderr, "level=warning msg=\"qzyrium protect handshake failed: %v\"\n", err)
	}
}

func qzyriumProtectRequest(sockPath string, op byte, targetFd int) error {
	sfd, err := syscall.Socket(syscall.AF_UNIX, syscall.SOCK_STREAM|syscall.SOCK_CLOEXEC, 0)
	if err != nil {
		return fmt.Errorf("protect socket(): %w", err)
	}
	defer syscall.Close(sfd)

	tv := syscall.Timeval{Sec: 2}
	if err := syscall.SetsockoptTimeval(sfd, syscall.SOL_SOCKET, syscall.SO_RCVTIMEO, &tv); err != nil {
		return fmt.Errorf("protect SO_RCVTIMEO: %w", err)
	}
	if err := syscall.SetsockoptTimeval(sfd, syscall.SOL_SOCKET, syscall.SO_SNDTIMEO, &tv); err != nil {
		return fmt.Errorf("protect SO_SNDTIMEO: %w", err)
	}

	if err := syscall.Connect(sfd, &syscall.SockaddrUnix{Name: sockPath}); err != nil {
		return fmt.Errorf("protect connect(%s): %w", sockPath, err)
	}

	var oob []byte
	if targetFd >= 0 {
		oob = syscall.UnixRights(targetFd)
	}
	req := []byte{op}
	for {
		_, err = syscall.SendmsgN(sfd, req, oob, nil, 0)
		if err == syscall.EINTR {
			continue
		}
		if err != nil {
			return fmt.Errorf("protect sendmsg(op=%d): %w", op, err)
		}
		break
	}

	var resp [1]byte
	var n int
	for {
		n, err = syscall.Read(sfd, resp[:])
		if err == syscall.EINTR {
			continue
		}
		if err != nil {
			return fmt.Errorf("protect read(op=%d): %w", op, err)
		}
		break
	}

	if n == 1 && resp[0] == 0 {
		return nil
	}
	return fmt.Errorf("protect rejected(op=%d, n=%d, status=%d)", op, n, resp[0])
}
