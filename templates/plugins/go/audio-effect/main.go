// Example audio effect plugin: a gain of one half, -6.02 dB, on every sample.
//
// The user adds it to the effects of a source, a bus or a track in the mixer.
// A block lasts 10 ms and is heard without the effect when it comes back more
// than 20 ms later, so the handler makes no slice and waits for nothing.
//
// One plugin can stand in several places of the mixer. This one remembers
// nothing from one block to the next; one that does, a filter or an echo,
// keeps it apart by block.Instance and forgets it in AudioEnd.
//
// Permission in plugin.json: audio-effect.
package main

import (
	"log"

	openrecord "github.com/BuuDevOff/OpenRecord/sdk/go"
)

const gain = 0.5

func main() {
	err := openrecord.Run(openrecord.Plugin{
		ID:      "org.openrecord.example.go-gain",
		Version: "1.0.0",
		Audio: func(_ *openrecord.Host, block *openrecord.Block) error {
			for i := range block.Samples {
				block.Samples[i] *= gain
			}
			return nil
		},
	})
	if err != nil {
		log.Fatal(err)
	}
}
