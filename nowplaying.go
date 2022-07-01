package nowplaying

import (
	"io"
	"log"
	"os"
)

var (
	OnInfoChange   = func() {}
	OnPlayerChange = func() {}
	OnStatusChange = func() {}
)

type Metadata struct {
	Title    string
	Artist   string
	Album    string
	Artwork  []byte
	Duration float64
	Position float64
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
	env := os.Getenv("NOWPLAYING_DEBUG")
	log.SetOutput(io.Discard)
	if len(env) > 0 {
		f, err := os.Open(env)
		if err != nil {
			log.Fatalln(err)
		}
		defer f.Close()
		log.SetOutput(f)
	}
}
