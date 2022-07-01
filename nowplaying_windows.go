package nowplaying

import (
	"bytes"
	"crypto/rand"
	"encoding/hex"
	"fmt"
	"log"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"strings"
	"syscall"
	"text/template"
	"time"
)

var (
	ps1Template *template.Template
)

func init() {
	ps1Template = template.New("nowplaying")
	ps1Template.Parse(`
[Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager, Windows.Media.Control, ContentType = WindowsRuntime] | Out-Null

Add-Type -AssemblyName System.Runtime.WindowsRuntime
$asTaskGeneric = ([System.WindowsRuntimeSystemExtensions].GetMethods() | ? { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation` + "`" + `1' })[0]
Function Await($WinRtTask, $ResultType) {
	$asTask = $asTaskGeneric.MakeGenericMethod($ResultType)
	$netTask = $asTask.Invoke($null, @($WinRtTask))
	$netTask.Wait(-1) | Out-Null
	$netTask.Result
}

$manager = Await ([Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager]::RequestAsync()) ([Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager])
$session = $manager.GetCurrentSession()
$rv = {{ if .Async }}Await ($session.{{ .Command }}) ([{{ .AsyncType }}]){{ else }}$session.{{ .Command }}{{ end }}
{{ .Other }}
	`)
}

type nowplaying struct{}

func New() Nowplaying {
	return &nowplaying{}
}

func (n *nowplaying) Close() {}

func (n *nowplaying) Start() {}

type action struct {
	Command   string
	Async     bool
	AsyncType string
	Other     string
}

func execAction(a action) (string, error) {
	var out bytes.Buffer
	if a.Other == "" {
		a.Other = "$rv"
	}
	err := ps1Template.Execute(&out, a)
	if err != nil {
		return "", err
	}
	rv, err := execScript(out.String())
	if err != nil {
		return "", err
	}
	return strings.TrimSpace(string(rv)), nil
}

func (np *nowplaying) playbackStatus() (string, error) {
	is, err := execAction(action{
		Command: "GetPlaybackInfo()",
		Other:   "$rv.PlaybackStatus",
	})
	if err != nil {
		return "", err
	}
	return is, nil
}

func (np *nowplaying) IsPlaying() bool {
	is, err := np.playbackStatus()
	if err != nil {
		log.Println(err)
		return false
	}
	return is == "Playing"
}

var lineRegex = regexp.MustCompile(`^\w+\s+:\s*(.*)$`)

func findLine(l string) string {
	finds := lineRegex.FindStringSubmatch(l)
	if len(finds) > 1 {
		return strings.Trim(finds[1], "\r")
	}
	return ""
}

type props struct {
	AlbumTitle string
	Artist     string
	Title      string
}

func (np *nowplaying) properties() (*props, error) {
	is, err := execAction(action{
		Command:   "TryGetMediaPropertiesAsync()",
		Async:     true,
		AsyncType: "Windows.Media.Control.GlobalSystemMediaTransportControlsSessionMediaProperties",
	})
	if err != nil {
		return nil, err
	}
	p := &props{}
	for _, l := range strings.Split(is, "\n") {
		switch {
		case strings.HasPrefix(l, "Title"):
			p.Title = findLine(l)
		case strings.HasPrefix(l, "Artist"):
			p.Artist = findLine(l)
		case strings.HasPrefix(l, "AlbumTitle"):
			p.AlbumTitle = findLine(l)
		}
	}
	return p, nil
}

type timeprops struct {
	EndTime   time.Time
	Position  time.Time
	StartTime time.Time
}

func (np *nowplaying) timeline() (*timeprops, error) {
	is, err := execAction(action{
		Command: "GetTimelineProperties()",
	})
	if err != nil {
		return nil, err
	}
	parseTime := func(s string) time.Time {
		t, err := time.Parse("15:04:05", s)
		if err == nil {
			return t
		}
		t, err = time.Parse("15:04:05.0000000", s)
		if err != nil {
			return time.Time{}
		}
		return t
	}
	t := &timeprops{}
	for _, l := range strings.Split(is, "\n") {
		switch {
		case strings.HasPrefix(l, "EndTime"):
			t.EndTime = parseTime(findLine(l))
		case strings.HasPrefix(l, "Position"):
			t.Position = parseTime(findLine(l))
		case strings.HasPrefix(l, "StartTime"):
			t.StartTime = parseTime(findLine(l))
		}
	}
	return t, nil
}

func (np *nowplaying) GetMetadata() *Metadata {
	pr, err := np.properties()
	if err != nil {
		log.Println(err)
		return nil
	}
	ti, err := np.timeline()
	if err != nil {
		log.Println(err)
		return nil
	}
	md := &Metadata{
		Title:    pr.Title,
		Artist:   pr.Artist,
		Album:    pr.AlbumTitle,
		Duration: ti.EndTime.Sub(ti.StartTime).Seconds(),
		Position: ti.Position.Sub(ti.StartTime).Seconds(),
	}
	return md
}

func (np *nowplaying) PlayPause() {
	_, err := execAction(action{
		Command:   "TryTogglePlayPauseAsync()",
		Async:     true,
		AsyncType: "bool",
	})
	if err != nil {
		log.Println(err)
	}
}

func (np *nowplaying) Play() {
	_, err := execAction(action{
		Command:   "TryPlayAsync()",
		Async:     true,
		AsyncType: "bool",
	})
	if err != nil {
		log.Println(err)
	}
}

func (np *nowplaying) Pause() {
	_, err := execAction(action{
		Command:   "TryPauseAsync()",
		Async:     true,
		AsyncType: "bool",
	})
	if err != nil {
		log.Println(err)
	}
}

func (np *nowplaying) Stop() {
	_, err := execAction(action{
		Command:   "TryStopAsync()",
		Async:     true,
		AsyncType: "bool",
	})
	if err != nil {
		log.Println(err)
	}
}

func (np *nowplaying) Next() {
	_, err := execAction(action{
		Command:   "TrySkipNextAsync()",
		Async:     true,
		AsyncType: "bool",
	})
	if err != nil {
		log.Println(err)
	}
}

func (np *nowplaying) Previous() {
	_, err := execAction(action{
		Command:   "TrySkipPreviousAsync()",
		Async:     true,
		AsyncType: "bool",
	})
	if err != nil {
		log.Println(err)
	}
}

func (np *nowplaying) Position() float64 {
	return np.GetMetadata().Position
}

func (np *nowplaying) SetPosition(position float64) {
	_, err := execAction(action{
		Command: fmt.Sprintf(
			"TryChangePlaybackPositionAsync(%d)",
			int64(time.Millisecond*10*time.Duration(position))),
		Async:     true,
		AsyncType: "bool",
	})
	if err != nil {
		log.Println(err)
	}
}

func (np *nowplaying) Seek(offset float64) {
	pos := np.Position()
	np.SetPosition(pos + offset)
}

func execScript(content string) ([]byte, error) {
	randBytes := make([]byte, 8)
	rand.Read(randBytes)
	var buf bytes.Buffer
	fp := filepath.Join(os.TempDir(), "nowplaying_"+hex.EncodeToString(randBytes)+".ps1")
	defer os.Remove(fp)
	bomUtf8 := []byte{0xEF, 0xBB, 0xBF}
	out := append(bomUtf8, []byte(content)...)
	err := os.WriteFile(fp, out, 0644)
	if err != nil {
		return nil, err
	}
	var er bytes.Buffer
	cmd := exec.Command("PowerShell", "-ExecutionPolicy", "Bypass", "-File", fp)
	cmd.Stdout = &buf
	cmd.Stderr = &er
	cmd.SysProcAttr = &syscall.SysProcAttr{HideWindow: true}
	if err = cmd.Run(); err != nil {
		log.Print(err)
		log.Print(er.String())
		return nil, err
	}
	return buf.Bytes(), nil
}
