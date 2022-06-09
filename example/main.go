package main

import (
	"log"

	np "github.com/aymanbagabas/nowplaying"
)

func main() {
	p := np.New()
	go p.Start()
	// np.OnInfoChange = func() {
	// 	log.Print("info changed")
	// 	_ = p.IsPlaying()
	// 	m := p.GetMetadata()
	// 	log.Printf("%s %f/%f", m.Title, p.Position(), m.Duration)
	// }
	// np.OnPlayerChange = func() {
	// 	_ = p.GetMetadata()
	// 	log.Print("player changed")
	// }
	// np.OnStatusChange = func() {
	// 	_ = p.GetMetadata()
	// 	log.Print("status changed")
	// 	is := p.IsPlaying()
	// 	log.Printf("is playing: %t", is)
	// }
	defer p.Close()
	// is := p.IsPlaying()
	// log.Printf("Is Playing: %v", is)
	m := p.GetMetadata()
	log.Printf("%s %f/%f", m.Title, p.Position(), m.Duration)
	// f, err := os.Create("artwork.jpg")
	// if err != nil {
	// 	log.Fatal(err)
	// }
	// defer f.Close()
	// f.Write(m.Artwork)
	// p.Start()
	p.PlayPause()
}
