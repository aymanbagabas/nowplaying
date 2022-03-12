package nowplaying

import "time"

type Metadata struct {
	Title        string
	Artist       string
	Album        string
	AlbumArtwork []byte
	Timestamp    time.Time
	Duration     float64
	ElapsedTime  float64
}

type NowPlaying interface {
	GetMetadata() Metadata
	TogglePlayPause()
	Play()
	Pause()
	Stop()
	Next()
	Previous()
}
