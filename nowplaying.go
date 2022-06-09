package nowplaying

import (
	"runtime"
)

var (
	OnInfoChange   = func() {}
	OnPlayerChange = func() {}
	OnStatusChange = func() {}
)

type Metadata struct {
	Title     string
	Artist    string
	Album     string
	Artwork   []byte
	Duration  float64
	Position  float64
	Timestamp int64
}

type Nowplaying interface {
	Start()
	Close()
	IsPlaying() bool
	GetMetadata() *Metadata
	PlayPause()
	Play()
	Pause()
	Stop()
	Next()
	Previous()
	Position() float64
	SetPosition(position float64)
	Seek(offset float64)
}

func init() {
	runtime.LockOSThread()
}
