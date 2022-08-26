package nowplaying

import (
	"runtime"
)

var (
	nowplayingReady func()
	nowplayingExit  func()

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

// Run initializes GUI and starts the event loop, then invokes the onReady
// callback. It blocks until systray.Quit() is called.
func Run(onReady func(), onExit func()) {
	register(onReady, onExit)
	nativeLoop()
}

// Register initializes GUI and registers the callbacks but relies on the
// caller to run the event loop somewhere else. It's useful if the program
// needs to show other UI elements, for example, webview.
// To overcome some OS weirdness, On macOS versions before Catalina, calling
// this does exactly the same as Run().
func register(onReady func(), onExit func()) {
	if onReady == nil {
		nowplayingReady = func() {}
	} else {
		// Run onReady on separate goroutine to avoid blocking event loop
		readyCh := make(chan interface{})
		go func() {
			<-readyCh
			onReady()
		}()
		nowplayingReady = func() {
			close(readyCh)
		}
	}
	// unlike onReady, onExit runs in the event loop to make sure it has time to
	// finish before the process terminates
	if onExit == nil {
		onExit = func() {}
	}
	nowplayingExit = onExit
	registerNowplaying()
}

// Quit the systray
func Quit() {
	quit()
}

func init() {
	runtime.LockOSThread()
}
