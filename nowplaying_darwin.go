package nowplaying

/*
   // Use export CGO_LDFLAGS_ALLOW=".*" to allow unknown flags

   #cgo darwin CFLAGS: -DDARWIN -x objective-c -fobjc-arc -I${SRCDIR}/include
   #cgo darwin LDFLAGS: -iframework /System/Library/PrivateFrameworks -lobjc -framework MediaRemote -framework Cocoa
   #include "nowplaying_darwin.h"
*/
import "C"
import (
	"time"
	"unsafe"
)

type nowplaying struct{}

func (np *nowplaying) IsPlaying() bool {
	is := bool(C.IsPlaying())
	return is
}

func (np *nowplaying) GetMetadata() *Metadata {
	m := C.struct_Metadata{}
	C.GetMetadata(&m)
	et := float64(m.elapsedTime)
	metadata := &Metadata{
		Title:     C.GoString(m.title),
		Artist:    C.GoString(m.artist),
		Album:     C.GoString(m.album),
		Artwork:   C.GoBytes(unsafe.Pointer(m.albumArtwork), C.int(m.albumArtworkLength)),
		Duration:  float64(m.duration),
		Timestamp: int64(m.timestamp),
	}
	metadata.Position = np.position(np.IsPlaying(), et, metadata.Timestamp)
	return metadata
}

func (np *nowplaying) PlayPause() {
	C.PlayPause()
}

func (np *nowplaying) Play() {
	C.Play()
}

func (np *nowplaying) Pause() {
	C.Pause()
}

func (np *nowplaying) Stop() {
	// MacOS does have a stop command, but it's not working
	// so we'll just pause and set the position to 0
	// C.Stop()
	np.Pause()
	np.SetPosition(0)
}

func (np *nowplaying) Next() {
	C.Next()
}

func (np *nowplaying) Previous() {
	C.Previous()
}

func (np *nowplaying) position(is bool, pos float64, ts int64) float64 {
	if is {
		t := time.Unix(ts, 0)
		ets := time.Since(t).Seconds()
		return ets + pos
	}
	return pos
}

func (np *nowplaying) Position() float64 {
	return np.GetMetadata().Position
}

func (np *nowplaying) SetPosition(position float64) {
	C.SetElapsedTime(C.double(position))
}

func (np *nowplaying) Seek(offset float64) {
	pos := np.Position()
	np.SetPosition(pos + offset)
}

func (np *nowplaying) Close() {
	C.quit()
}

func New() Nowplaying {
	np := &nowplaying{}
	C.registerNowplaying()
	return np
}

func (np *nowplaying) Start() {
	C.nativeLoop()
}

//export onInfoChange
func onInfoChange() {
	OnInfoChange()
}

//export onPlayerChange
func onPlayerChange() {
	OnPlayerChange()
}

//export onStatusChange
func onStatusChange() {
	OnStatusChange()
}
