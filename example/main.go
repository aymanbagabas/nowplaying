package main

import (
	"fmt"

	np "github.com/aymanbagabas/nowplaying"
)

func main() {
	p := np.New()
	go p.Start()
	// np.OnInfoChange = func() {
	// 	fmt.Print("info changed")
	// 	_ = p.IsPlaying()
	// 	m := p.GetMetadata()
	// 	fmt.Printf("%s %f/%f", m.Title, p.Position(), m.Duration)
	// }
	// np.OnPlayerChange = func() {
	// 	_ = p.GetMetadata()
	// 	fmt.Print("player changed")
	// }
	// np.OnStatusChange = func() {
	// 	_ = p.GetMetadata()
	// 	fmt.Print("status changed")
	// 	is := p.IsPlaying()
	// 	fmt.Printf("is playing: %t", is)
	// }
	defer p.Close()
	is := p.IsPlaying()
	fmt.Printf("Is Playing: %v\n", is)
	p.SetPosition(10)
	m := p.GetMetadata()
	fmt.Printf("%s %f/%f\n", m.Title, m.Position, m.Duration)
	// f, err := os.Create("artwork.jpg")
	// if err != nil {
	// 	log.Fatal(err)
	// }
	// defer f.Close()
	// f.Write(m.Artwork)
	// p.Start()
	// p.PlayPause()
}
