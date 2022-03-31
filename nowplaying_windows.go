package nowplaying

import (
	"log"
	"time"

	"github.com/aymanbagabas/nowplaying/internal/winrt"
	"github.com/go-ole/go-ole"
)

type nowplaying struct {
}

func New() Nowplaying {
	np := &nowplaying{}
	return np
}

func (n *nowplaying) Close() {

}

func (n *nowplaying) Start() {
	// runtime.LockOSThread()
	// defer runtime.UnlockOSThread()
	ole.RoInitialize(1)
	man, err := winrt.GlobalSystemMediaTransportControlsSessionManager()
	if err != nil {
		log.Panicf("manager %s", err)
	}
	sess, err := man.RequestAsync()
	log.Print(sess.Handler.Status)
	time.Sleep(time.Second * 5)
	log.Print(sess.Handler.Status)
	time.Sleep(time.Second * 5)
	log.Print(sess.Handler.Status)

	// s := sess.GetResults()
	// s.GetIids()
	// c := s.GetCurrentSession()
	// p := c.GetPlaybackInfo()
	// i := p.PlaybackStatus()
	log.Printf("%T %T %T %T %T", man, sess)
}

func (np *nowplaying) IsPlaying() bool {
	return false
}

func (np *nowplaying) GetMetadata() *Metadata {
	return &Metadata{}
}

func (np *nowplaying) PlayPause() {
}

func (np *nowplaying) Play() {
}

func (np *nowplaying) Pause() {
}

func (np *nowplaying) Stop() {
}

func (np *nowplaying) Next() {
}

func (np *nowplaying) Previous() {
}

func (np *nowplaying) Position() float64 {
	return 0
}

func (np *nowplaying) SetPosition(position float64) {
}

func (np *nowplaying) Seek(offset float64) {
}
