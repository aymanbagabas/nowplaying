package nowplaying

/*
   #cgo darwin CFLAGS: -DDARWIN -x objective-c -fobjc-arc -I${SRCDIR}/include
   #cgo darwin LDFLAGS: -iframework /System/Library/PrivateFrameworks -lobjc -framework MediaRemote -framework Cocoa
   #include "nowplaying.h"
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
	metadata := &Metadata{
		Title:     C.GoString(m.title),
		Artist:    C.GoString(m.artist),
		Album:     C.GoString(m.album),
		Artwork:   C.GoBytes(unsafe.Pointer(m.albumArtwork), C.int(m.albumArtworkLength)),
		Duration:  float64(m.duration),
		Position:  float64(m.elapsedTime),
		Timestamp: int64(m.timestamp),
	}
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
	C.Stop()
}

func (np *nowplaying) Next() {
	C.Next()
}

func (np *nowplaying) Previous() {
	C.Previous()
}

func (np *nowplaying) Position() float64 {
	is := np.IsPlaying()
	m := np.GetMetadata()
	pos := m.Position
	if is {
		ts := time.Unix(m.Timestamp, 0)
		ets := time.Since(ts).Seconds()
		return ets + pos
	}
	return pos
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
