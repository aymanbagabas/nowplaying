package nowplaying

import (
	"fmt"
	"log"
	"time"

	"github.com/zzl/go-winrtapi/winrt"
)

var (
	sess winrt
)

func init() {
	winrt.Initialize()
	winrt.
}

func registerNowplaying() {
}

func nativeLoop() {
}

func quit() {
}

func IsPlaying() bool {
	is, err := playbackStatus()
	if err != nil {
		log.Println(err)
		return false
	}
	return is == "Playing"
}
func GetMetadata() *Metadata {
	pr, err := properties()
	if err != nil {
		log.Println(err)
		return nil
	}
	ti, err := timeline()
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

func PlayPause() {
	_, err := execAction(action{
		Command:   "TryTogglePlayPauseAsync()",
		Async:     true,
		AsyncType: "bool",
	})
	if err != nil {
		log.Println(err)
	}
}

func Play() {
	_, err := execAction(action{
		Command:   "TryPlayAsync()",
		Async:     true,
		AsyncType: "bool",
	})
	if err != nil {
		log.Println(err)
	}
}

func Pause() {
	_, err := execAction(action{
		Command:   "TryPauseAsync()",
		Async:     true,
		AsyncType: "bool",
	})
	if err != nil {
		log.Println(err)
	}
}

func Stop() {
	_, err := execAction(action{
		Command:   "TryStopAsync()",
		Async:     true,
		AsyncType: "bool",
	})
	if err != nil {
		log.Println(err)
	}
}

func Next() {
	_, err := execAction(action{
		Command:   "TrySkipNextAsync()",
		Async:     true,
		AsyncType: "bool",
	})
	if err != nil {
		log.Println(err)
	}
}

func Previous() {
	_, err := execAction(action{
		Command:   "TrySkipPreviousAsync()",
		Async:     true,
		AsyncType: "bool",
	})
	if err != nil {
		log.Println(err)
	}
}

func Position() float64 {
	return GetMetadata().Position
}

func SetPosition(position float64) {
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

func Seek(offset float64) {
	pos := Position()
	SetPosition(pos + offset)
}
