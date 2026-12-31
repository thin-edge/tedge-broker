package main

import (
	"fmt"
	"net"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"time"
)

// Broker kinds.
const (
	KindTedgeBroker = "tedge-broker"
	KindNATS        = "nats"
	KindMosquitto   = "mosquitto"
)

// hasNATS reports whether the kind serves NATS and JetStream.
func hasNATS(kind string) bool { return kind != KindMosquitto }

// broker is one broker process on free local ports, in its own directory.
type broker struct {
	kind     string
	bin      string
	dir      string
	runDir   string // in RAM; removed by stop
	natsPort int
	mqttPort int
	cmd      *exec.Cmd
	log      *os.File
}

func freePort() int {
	l, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		panic(err)
	}
	defer l.Close()
	return l.Addr().(*net.TCPAddr).Port
}

func startBroker(kind, bin, parent string) (*broker, error) {
	dir, err := os.MkdirTemp(parent, kind+"-")
	if err != nil {
		return nil, err
	}
	b := &broker{kind: kind, bin: bin, dir: dir, mqttPort: freePort()}
	if hasNATS(kind) {
		b.natsPort = freePort()
	}
	store := filepath.Join(dir, "store")
	if err := os.MkdirAll(store, 0o755); err != nil {
		return nil, err
	}
	var args []string
	switch kind {
	case KindNATS, KindTedgeBroker:
		// The same file for both: what the conformance suite gives them
		extra := ""
		if kind == KindTedgeBroker && runtime.GOOS == "linux" {
			// As on a device, where it is in /run
			run, err := os.MkdirTemp("/dev/shm", "broker-bench-")
			if err == nil {
				b.runDir = run
				extra = fmt.Sprintf("  runtime_dir: %q\n", run)
			}
		}
		conf := fmt.Sprintf("server_name: bench\nlisten: 127.0.0.1:%d\njetstream {\n  store_dir: %q\n%s}\nmqtt {\n  listen: 127.0.0.1:%d\n}\n",
			b.natsPort, store, extra, b.mqttPort)
		path := filepath.Join(dir, "broker.conf")
		if err := os.WriteFile(path, []byte(conf), 0o644); err != nil {
			return nil, err
		}
		args = []string{"-c", path}
	case KindMosquitto:
		conf := fmt.Sprintf("listener %d 127.0.0.1\nallow_anonymous true\npersistence true\npersistence_location %s/\n",
			b.mqttPort, store)
		path := filepath.Join(dir, "mosquitto.conf")
		if err := os.WriteFile(path, []byte(conf), 0o644); err != nil {
			return nil, err
		}
		args = []string{"-c", path}
	default:
		return nil, fmt.Errorf("unknown broker kind %q", kind)
	}
	if b.log, err = os.Create(filepath.Join(dir, "broker.log")); err != nil {
		return nil, err
	}
	b.cmd = exec.Command(b.bin, args...)
	b.cmd.Stdout, b.cmd.Stderr = b.log, b.log
	if err := b.cmd.Start(); err != nil {
		return nil, err
	}
	for _, p := range []int{b.natsPort, b.mqttPort} {
		if p == 0 {
			continue
		}
		if err := waitPort(p, 20*time.Second); err != nil {
			b.stop()
			return nil, fmt.Errorf("%s did not open port %d (see %s): %w", kind, p, b.log.Name(), err)
		}
	}
	return b, nil
}

func (b *broker) pid() int { return b.cmd.Process.Pid }

func (b *broker) natsURL() string { return fmt.Sprintf("nats://127.0.0.1:%d", b.natsPort) }
func (b *broker) mqttURL() string { return fmt.Sprintf("tcp://127.0.0.1:%d", b.mqttPort) }

func (b *broker) stop() {
	if b.cmd == nil || b.cmd.Process == nil {
		return
	}
	_ = b.cmd.Process.Signal(os.Interrupt)
	done := make(chan struct{})
	go func() { _ = b.cmd.Wait(); close(done) }()
	select {
	case <-done:
	case <-time.After(10 * time.Second):
		_ = b.cmd.Process.Kill()
		<-done
	}
	b.cmd = nil
	b.log.Close()
	if b.runDir != "" {
		_ = os.RemoveAll(b.runDir)
	}
}

func waitPort(port int, timeout time.Duration) error {
	deadline := time.Now().Add(timeout)
	var err error
	for time.Now().Before(deadline) {
		var c net.Conn
		c, err = net.DialTimeout("tcp", fmt.Sprintf("127.0.0.1:%d", port), 200*time.Millisecond)
		if err == nil {
			c.Close()
			return nil
		}
		time.Sleep(50 * time.Millisecond)
	}
	return err
}
