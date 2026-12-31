package openrecord

import (
	"encoding/json"
	"errors"
	"image/color"
	"math"
	"slices"
	"testing"
	"time"
)

func TestWhatHappensReachesItsHandler(t *testing.T) {
	seen := make(chan string, 1)
	var h *fakeHost
	h = start(t, Plugin{
		Start: func(host *Host) error {
			if err := host.Listen(1, Listening{Sound: "bus-3", Bands: 32}); err != nil {
				t.Error(err)
			}
			if err := host.WatchInputs(true, false, false); err != nil {
				t.Error(err)
			}
			if err := host.OfferActions([]Action{{"start", Label{"en": "Start"}}}); err != nil {
				t.Error(err)
			}
			for _, err := range []error{
				host.Listen(8, Listening{}),
				host.Listen(0, Listening{Bands: 129}),
				host.StopListening(-1),
				host.OfferActions([]Action{{"Start", Label{"en": "Start"}}}),
				host.OfferActions([]Action{{"a", Label{"en": "A"}}, {"a", Label{"en": "A"}}}),
			} {
				if !errors.Is(err, ErrInvalid) {
					t.Error(err)
				}
			}
			return nil
		},
		Spectrum: func(_ *Host, heard *Heard) error {
			if heard.Listener != 1 || heard.Time != time.Millisecond || heard.Bands[0] != 9 {
				t.Errorf("%+v", heard)
			}
			seen <- "spectrum"
			return nil
		},
		NowPlaying: func(_ *Host, playing *Playing, art []byte) error {
			if playing != nil || !slices.Equal(art, awkward) {
				t.Errorf("%+v %v", playing, art)
			}
			seen <- "now playing"
			return nil
		},
		Inputs: func(_ *Host, at time.Duration, inputs []Input) error {
			if at != time.Microsecond || inputs[0].Code != "KeyA" {
				t.Errorf("%v %+v", at, inputs)
			}
			seen <- "inputs"
			return nil
		},
		InputsPaused: func(_ *Host, paused bool) { seen <- "paused" },
		Action:       func(_ *Host, id string) error { seen <- id; return nil },
		Scenes:       func(_ *Host, active string, names []string) error { seen <- active; return nil },
	})
	h.expect(`{"type":"request","id":1,"call":{"op":"listen","listener":1,"sound":"bus-3","bands":32,"wave":0,"per_second":30}}`)
	h.send(`{"type":"reply","id":1,"outcome":"done"}`)
	h.expect(`{"type":"request","id":2,"call":{"op":"watch-inputs","keyboard":true,"mouse":false,"gamepads":false}}`)
	h.send(`{"type":"reply","id":2,"outcome":"done"}`)
	h.expect(`{"type":"request","id":3,"call":{"op":"offer-actions","actions":[{"id":"start","label":{"en":"Start"}}]}}`)
	h.send(`{"type":"reply","id":3,"outcome":"done"}`)
	for _, one := range []struct {
		body, want string
		payload    []byte
	}{
		{`{"type":"spectrum","listener":1,"time_us":1000,"peak":[1,2],"rms":[1,2],"bands":[9],"wave":[]}`, "spectrum", nil},
		{`{"type":"now-playing","art_bytes":8}`, "now playing", awkward},
		{`{"type":"inputs","time_us":1,"events":[{"what":"key","code":"KeyA","down":true}]}`, "inputs", nil},
		{`{"type":"inputs-paused","paused":true}`, "paused", nil},
		{`{"type":"action","action":"start"}`, "start", nil},
		{`{"type":"scenes","active":"Game","names":["Game"]}`, "Game", nil},
	} {
		h.send(one.body, one.payload...)
		if got := <-seen; got != one.want {
			t.Errorf("%s: %s", one.want, got)
		}
	}
	h.stop()
}

func TestASoundThatWaitsGivesWayToTheNewest(t *testing.T) {
	s := newSession(Plugin{}, nil, nil)
	heard := func(listener, band int) {
		m := hostMessage{kind: kindSpectrum, live: &live{heard: Heard{Listener: listener, Bands: []uint16{uint16(band)}}}}
		s.push(event{message: m})
	}
	for band := range 100 {
		heard(0, band)
		heard(1, band)
	}
	if len(s.queue) != 2 || s.queue[0].message.live.heard.Bands[0] != 99 {
		t.Errorf("%d wait", len(s.queue))
	}
}

func TestTheSettingsOfTheNewKinds(t *testing.T) {
	label := Label{"en": "One"}
	settings := []Setting{
		Toggle{Key: "on", Label: label},
		Slider{Key: "size", Label: label, Min: 0, Max: 4, Step: 0.5, Default: 1.5, OnlyWhen: When{"on", "true"}},
		Color{Key: "tint", Label: label, Default: color.NRGBA{1, 2, 3, 255}},
		Text{Key: "title", Label: label, Default: "Hi", MaxChars: 9},
		File{Key: "font", Label: label, Extensions: []string{"ttf"}},
		SoundPick{Key: "heard", Label: label},
	}
	if err := checkSettings(settings); err != nil {
		t.Fatal(err)
	}
	body, err := json.Marshal(settings[1:])
	want := `[{"type":"number","key":"size","label":{"en":"One"},"min":0,"max":4,"step":0.5,"default":1.5,"only_when":["on","true"]},` +
		`{"type":"color","key":"tint","label":{"en":"One"},"default":"#010203ff"},` +
		`{"type":"text","key":"title","label":{"en":"One"},"default":"Hi","max_chars":9},` +
		`{"type":"file","key":"font","label":{"en":"One"},"extensions":["ttf"]},` +
		`{"type":"sound","key":"heard","label":{"en":"One"}}]`
	if err != nil || string(body) != want {
		t.Errorf("%v\n%s", err, body)
	}
	values := Values{}
	for _, setting := range settings {
		values[setting.name()] = setting.initial()
	}
	if values.Number("size") != 1.5 || values.Color("tint") != (color.NRGBA{1, 2, 3, 255}) || values["title"] != "Hi" {
		t.Errorf("%v", values)
	}
	if values.Color("title") != (color.NRGBA{}) || values.Number("title") != 0 {
		t.Error("what is no color nor number")
	}
	slider := func(min, max, step, first float64) Setting {
		return Slider{Key: "a", Label: label, Min: min, Max: max, Step: step, Default: first}
	}
	for i, wrong := range []Setting{
		slider(0, 0, 1, 0), slider(0, 1, 0, 0), slider(0, 1, 2, 0), slider(0, 1, 1, 2), slider(0, math.Inf(1), 1, 0), slider(0, 1, math.NaN(), 0),
		Text{Key: "a", Label: label}, Text{Key: "a", Label: label, MaxChars: 1025}, Text{Key: "a", Label: label, MaxChars: 1, Default: "ab"},
		File{Key: "a", Label: label}, File{Key: "a", Label: label, Extensions: []string{"TTF"}}, File{Key: "a", Label: label, Extensions: []string{"é"}},
		Color{Key: "a", Label: label, OnlyWhen: When{"a", "b"}}, Color{Key: "a"}, SoundPick{Key: "A", Label: label},
	} {
		if err := checkSettings([]Setting{wrong}); !errors.Is(err, ErrInvalid) {
			t.Errorf("case %d: %v", i, err)
		}
	}
}
