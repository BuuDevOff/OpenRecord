// Example widget plugin: a text that Open Record draws, changed at each tick,
// about once a second.
//
// Permission in plugin.json: video-source.
package main

import (
	"fmt"
	"log"

	openrecord "github.com/BuuDevOff/OpenRecord/sdk/go"
)

func main() {
	ticks := 0
	err := openrecord.Run(openrecord.Plugin{
		ID:      "org.openrecord.example.go-widget",
		Version: "1.0.0",
		Tick: func(host *openrecord.Host) error {
			ticks++
			return host.ShowText(fmt.Sprintf("Ticks: %d", ticks))
		},
	})
	if err != nil {
		log.Fatal(err)
	}
}
