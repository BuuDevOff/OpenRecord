package openrecord

import (
	"bytes"
	"encoding/binary"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"slices"
	"strings"
	"sync"
	"testing"
	"time"
)

const hello = `{"type":"hello","protocol":1,"host_api":"0.1.3","plugin_id":"org.example.test","granted":["notify"]}`

// fakeHost is Open Record's end of the pipes.
type fakeHost struct {
	t     *testing.T
	in    *io.PipeWriter
	out   *io.PipeReader
	ended chan error
}

func start(t *testing.T, plugin Plugin) *fakeHost {
	t.Helper()
	plugin.ID, plugin.Version = "org.example.test", "1.0.0"
	fromHost, toPlugin := io.Pipe()
	fromPlugin, toHost := io.Pipe()
	h := &fakeHost{t, toPlugin, fromPlugin, make(chan error, 1)}
	go func() {
		h.ended <- serve(plugin, fromHost, toHost)
		toHost.Close()
	}()
	h.send(hello)
	h.expect(`{"type":"welcome","protocol":1,"plugin_id":"org.example.test","plugin_version":"1.0.0"}`)
	t.Cleanup(func() { toPlugin.Close(); fromPlugin.Close() })
	return h
}

func (h *fakeHost) send(body string, payload ...byte) {
	h.t.Helper()
	if _, err := h.in.Write(framed(body, payload...)); err != nil {
		h.t.Fatal(err)
	}
}

// receive reads the next message, and the bytes that follow it.
func (h *fakeHost) receive() (string, []byte) {
	h.t.Helper()
	var length [4]byte
	if _, err := io.ReadFull(h.out, length[:]); err != nil {
		h.t.Fatal(err)
	}
	body := make([]byte, binary.LittleEndian.Uint32(length[:]))
	if _, err := io.ReadFull(h.out, body); err != nil {
		h.t.Fatal(err)
	}
	var message struct{ Bytes int }
	if err := json.Unmarshal(body, &message); err != nil {
		h.t.Fatal(err)
	}
	payload := make([]byte, message.Bytes)
	if _, err := io.ReadFull(h.out, payload); err != nil {
		h.t.Fatal(err)
	}
	return string(body), payload
}

func (h *fakeHost) expect(body string, payload ...byte) {
	h.t.Helper()
	got, bytesGot := h.receive()
	if got != body || !bytes.Equal(bytesGot, payload) {
		h.t.Fatalf("got  %s %v\nwant %s %v", got, bytesGot, body, payload)
	}
}

func (h *fakeHost) end() error {
	h.t.Helper()
	select {
	case err := <-h.ended:
		return err
	case <-time.After(10 * time.Second):
		h.t.Fatal("Run did not return")
		return nil
	}
}

// stop asks the plugin to stop, and checks that it says goodbye.
func (h *fakeHost) stop() {
	h.t.Helper()
	h.send(`{"type":"shutdown"}`)
	h.expect(`{"type":"goodbye"}`)
	if err := h.end(); err != nil {
		h.t.Error(err)
	}
}

func TestAPluginAsksTicksAndSaysGoodbye(t *testing.T) {
	stopped := false
	h := start(t, Plugin{
		Start: func(host *Host) error {
			if !host.Holds("notify") || host.Holds("storage") || host.API() != "0.1.3" || host.PluginID() != "org.example.test" || host.Version() != "1.0.0" {
				t.Error("the host says something else than hello")
			}
			if err := host.Notify("<Hi> & \"é\""); err != nil {
				t.Error(err)
			}
			if err := host.Store("k", "v"); !errors.Is(err, ErrNotGranted) {
				t.Error(err)
			}
			return nil
		},
		Tick: func(host *Host) error { return host.ShowText("a\nb") },
		Stop: func(host *Host) {
			stopped = true
			if err := host.Notify("late"); err != ErrStopped {
				t.Error(err)
			}
		},
	})
	var request struct {
		ID   int
		Call struct{ Op, Text, Key, Value string }
	}
	ask := func() string {
		body, _ := h.receive()
		if err := json.Unmarshal([]byte(body), &request); err != nil {
			t.Fatal(err)
		}
		return body
	}
	if ask(); request.ID != 1 || request.Call.Op != "notify" || request.Call.Text != "<Hi> & \"é\"" {
		t.Errorf("%+v", request)
	}
	h.send(`{"type":"reply","id":1,"outcome":"done"}`)
	if body := ask(); body != `{"type":"request","id":2,"call":{"op":"store","key":"k","value":"v"}}` {
		t.Error(body)
	}
	h.send(`{"type":"reply","id":2,"outcome":{"refused":"not-granted"}}`)
	h.send(`{"type":"ping","seq":1}`)
	h.expect(`{"type":"pong","seq":1}`)
	h.expect(`{"type":"request","id":3,"call":{"op":"show-text","text":"a\nb"}}`)
	h.send(`{"type":"reply","id":3,"outcome":"done"}`)
	h.stop()
	if !stopped {
		t.Error("Stop was not called")
	}
}

func TestHeartbeatsAreAnsweredWhileAHandlerWorks(t *testing.T) {
	entered, leave := make(chan bool), make(chan bool)
	ticks := make(chan bool, 10)
	h := start(t, Plugin{
		Draw: func(*Host, Ask) (*Picture, error) {
			entered <- true
			<-leave
			return nil, nil
		},
		Tick: func(*Host) error { ticks <- true; return nil },
	})
	h.send(`{"type":"draw-frame","seq":9,"time_us":0}`)
	<-entered
	for seq := range 5 {
		h.send(fmt.Sprintf(`{"type":"ping","seq":%d}`, seq))
		h.expect(fmt.Sprintf(`{"type":"pong","seq":%d}`, seq))
	}
	leave <- true
	h.expect(`{"type":"no-frame","seq":9}`)
	h.stop()
	if len(ticks) != 1 {
		t.Errorf("%d ticks for the time one handler took", len(ticks))
	}
}

// What a text pipe would change: line ends, and the end of a file.
var awkward = []byte{0x0A, 0x0D, 0x1A, 0x00, 0x0D, 0x0A, 0xFF, 0x1A}

func TestPicturesAreDrawnWithTheirSettings(t *testing.T) {
	var ended []uint32
	picture := &Picture{Width: 2, Height: 1, RGBA: awkward}
	h := start(t, Plugin{
		Settings: []Setting{
			Toggle{Key: "name", Label: Label{"en": "Name"}, Default: true},
			Choice{Key: "on", Label: Label{"en": "On"}, Options: []Option{{"all", Label{"en": "All"}}}, Default: "all"},
			Image{Key: "logo", Label: Label{"en": "Logo"}},
		},
		Draw: func(host *Host, ask Ask) (*Picture, error) {
			switch {
			case ask.Picture == 0 && ask.Settings.On("name") && ask.Settings["on"] == "all":
				return picture, nil
			case ask.Picture == 2 && ask.Settings["logo"] == "pictures/a.png" && ask.Time == time.Millisecond:
				return nil, nil
			case ask.Picture == 3:
				return &Picture{Width: 2, Height: 2, RGBA: make([]byte, 15)}, nil
			}
			t.Errorf("%+v", ask)
			return nil, nil
		},
		PictureEnd: func(_ *Host, picture uint32) { ended = append(ended, picture) },
	})
	h.expect(`{"type":"request","id":1,"call":{"op":"offer-settings","settings":[` +
		`{"type":"toggle","key":"name","label":{"en":"Name"},"default":true},` +
		`{"type":"choice","key":"on","label":{"en":"On"},"options":[{"value":"all","label":{"en":"All"}}],"default":"all"},` +
		`{"type":"picture","key":"logo","label":{"en":"Logo"}}]}}`)
	h.send(`{"type":"reply","id":1,"outcome":"done"}`)
	h.send(`{"type":"draw-frame","seq":1,"time_us":0}`)
	h.expect(`{"type":"video-frame","seq":1,"width":2,"height":1,"bytes":8}`, awkward...)
	h.send(`{"type":"picture-settings","picture":2,"settings":{"logo":"pictures/a.png"}}`)
	h.send(`{"type":"draw-frame","seq":2,"time_us":1000,"picture":2}`)
	h.expect(`{"type":"no-frame","seq":2}`)
	h.send(`{"type":"end-picture","picture":2}`)
	h.send(`{"type":"draw-frame","seq":3,"time_us":0,"picture":3}`)
	if body, _ := h.receive(); !strings.Contains(body, "2 x 2 with 15 bytes") {
		t.Error(body)
	}
	h.expect(`{"type":"no-frame","seq":3}`)
	h.stop()
	if !slices.Equal(ended, []uint32{2}) {
		t.Error(ended)
	}
}

func TestALargePictureCrossesWhole(t *testing.T) {
	picture := NewPicture(3840, 2160)
	for i := range picture.RGBA {
		picture.RGBA[i] = byte(i * 7)
	}
	h := start(t, Plugin{Draw: func(*Host, Ask) (*Picture, error) { return picture, nil }})
	h.send(`{"type":"draw-frame","seq":1,"time_us":0}`)
	h.expect(`{"type":"video-frame","seq":1,"width":3840,"height":2160,"bytes":33177600}`, picture.RGBA...)
	h.stop()
}

func soundBytes(samples ...float32) []byte {
	var out bytes.Buffer
	binary.Write(&out, binary.LittleEndian, samples)
	return out.Bytes()
}

func TestSoundIsProcessedInOrderAndStaysAsItWasOnAnError(t *testing.T) {
	var ended uint32
	h := start(t, Plugin{
		Audio: func(_ *Host, block *Block) error {
			if block.Instance == 1 {
				block.Samples[0] = 9
				return errors.New("not today")
			}
			if block.SampleRate != 48_000 || block.Channels != 2 || block.Instance != 3 {
				t.Errorf("%+v", block)
			}
			for i := range block.Samples {
				block.Samples[i] *= 0.5
			}
			return nil
		},
		AudioEnd: func(_ *Host, instance uint32) { ended = instance },
	})
	h.send(`{"type":"process-audio","seq":1,"sample_rate":48000,"channels":2,"instance":3,"bytes":8}`, soundBytes(1, -1)...)
	h.expect(`{"type":"audio-block","seq":1,"bytes":8}`, soundBytes(0.5, -0.5)...)
	h.send(`{"type":"process-audio","seq":2,"sample_rate":48000,"channels":2,"instance":1,"bytes":8}`, soundBytes(0.25, -1)...)
	h.expect(`{"type":"log","text":"Audio: not today"}`)
	h.expect(`{"type":"audio-block","seq":2,"bytes":8}`, soundBytes(0.25, -1)...)
	h.send(`{"type":"end-audio","instance":3}`)
	h.stop()
	if ended != 3 {
		t.Error(ended)
	}
}

func TestASourceGivesTheSoundAskedForOrSilence(t *testing.T) {
	count := 8
	h := start(t, Plugin{Sound: func(_ *Host, ask SoundAsk) (Sound, error) {
		if ask.Ms != 1 {
			t.Error(ask.Ms)
		}
		return Sound{SampleRate: 8_000, Channels: 1, Samples: make([]float32, count)}, nil
	}})
	h.send(`{"type":"make-sound","seq":4,"ms":1}`)
	h.expect(`{"type":"sound-block","seq":4,"sample_rate":8000,"channels":1,"bytes":32}`, make([]byte, 32)...)
	count = 4
	h.send(`{"type":"make-sound","seq":5,"ms":1}`)
	h.expect(`{"type":"log","text":"Sound: 4 samples for 1 ms of 1 channels at 8000 a second, which take 8"}`)
	h.expect(`{"type":"sound-block","seq":5,"sample_rate":8000,"channels":1,"bytes":0}`)
	h.stop()
}

func TestAPictureIsFilteredInPlace(t *testing.T) {
	h := start(t, Plugin{Filter: func(_ *Host, frame *Frame) error {
		if frame.Instance != 2 || frame.Width != 2 || frame.Height != 1 || !bytes.Equal(frame.RGBA, awkward) {
			t.Errorf("%+v", frame)
		}
		slices.Reverse(frame.RGBA)
		return nil
	}})
	turned := slices.Clone(awkward)
	slices.Reverse(turned)
	for range 3 { // The buffer is used again.
		h.send(`{"type":"filter-frame","seq":7,"instance":2,"time_us":30,"width":2,"height":1,"bytes":8}`, awkward...)
		h.expect(`{"type":"filtered-frame","seq":7,"bytes":8}`, turned...)
	}
	h.stop()
}

func TestAPluginWithoutHandlersAnswersAll(t *testing.T) {
	h := start(t, Plugin{})
	h.send(`{"type":"draw-frame","seq":1,"time_us":0}`)
	h.expect(`{"type":"no-frame","seq":1}`)
	h.send(`{"type":"process-audio","seq":2,"sample_rate":48000,"channels":2,"bytes":8}`, awkward...)
	h.expect(`{"type":"audio-block","seq":2,"bytes":8}`, awkward...)
	h.send(`{"type":"filter-frame","seq":3,"instance":2,"time_us":30,"width":2,"height":1,"bytes":8}`, awkward...)
	h.expect(`{"type":"filtered-frame","seq":3,"bytes":8}`, awkward...)
	h.send(`{"type":"make-sound","seq":4,"ms":20}`)
	h.expect(`{"type":"sound-block","seq":4,"sample_rate":48000,"channels":2,"bytes":0}`)
	h.send(`{"type":"viewers","platforms":[]}`)
	h.send(`{"type":"packet","pts_us":0,"dts_us":0,"keyframe":true,"bytes":1}`, 1)
	h.send(`{"type":"stream-end"}`)
	h.stop()
}

func TestAStreamIsTakenToItsEndEvenWhenThePluginStops(t *testing.T) {
	var got []byte
	var codec string
	ended := false
	h := start(t, Plugin{
		StreamStart: func(_ *Host, stream Stream) error { codec = stream.Video.Codec; return nil },
		Packet: func(_ *Host, packet *Packet) error {
			time.Sleep(time.Millisecond)
			got = append(got, packet.Data...)
			return nil
		},
		StreamEnd: func(*Host) error { ended = true; return nil },
	})
	h.send(`{"type":"stream-start","video":{"codec":"av1","width":2,"height":2,"fps_num":1,"fps_den":1,"framing":"obu","config":""},"audio":[]}`)
	var want []byte
	for i := range 20 {
		data := bytes.Repeat([]byte{byte(i)}, 1+i*50)
		h.send(fmt.Sprintf(`{"type":"packet","pts_us":0,"dts_us":0,"keyframe":true,"bytes":%d}`, len(data)), data...)
		want = append(want, data...)
	}
	h.send(`{"type":"stream-end"}`)
	h.stop()
	if codec != "av1" || !ended || !bytes.Equal(got, want) {
		t.Errorf("%s, %v, %d bytes of %d", codec, ended, len(got), len(want))
	}
}

func TestAPluginBehindOnAStreamIsReadNoFurther(t *testing.T) {
	leave := make(chan bool)
	packets := 0
	h := start(t, Plugin{Packet: func(host *Host, _ *Packet) error {
		if packets++; packets == 1 {
			<-leave
			return host.Notify("behind")
		}
		return nil
	}})
	sent := make(chan int, 1000)
	go func() {
		for i := range 600 {
			frame := framed(`{"type":"packet","pts_us":0,"dts_us":0,"keyframe":true,"bytes":1024}`, make([]byte, 1024)...)
			if _, err := h.in.Write(frame); err != nil {
				return
			}
			sent <- i
		}
		h.in.Write(framed(`{"type":"reply","id":1,"outcome":"done"}`))
		h.in.Write(framed(`{"type":"shutdown"}`))
	}()
	for deadline := time.Now().Add(10 * time.Second); len(sent) < 256 && time.Now().Before(deadline); {
		time.Sleep(time.Millisecond)
	}
	time.Sleep(50 * time.Millisecond) // For more to come, if it could.
	// 256 packets, the one in hand and what the reader's buffer holds.
	if n := len(sent); n < 256 || n > 400 {
		t.Errorf("%d packets taken", n)
	}
	// The answer to a request comes behind the packets: they are read on.
	leave <- true
	h.expect(`{"type":"request","id":1,"call":{"op":"notify","text":"behind"}}`)
	h.expect(`{"type":"goodbye"}`)
	if err := h.end(); err != nil || packets != 600 {
		t.Errorf("%v, %d packets", err, packets)
	}
}

func TestAStuckHandlerDoesNotKeepThePluginFromStopping(t *testing.T) {
	entered := make(chan bool)
	h := start(t, Plugin{Tick: func(*Host) error { entered <- true; select {} }})
	h.send(`{"type":"ping","seq":1}`)
	h.expect(`{"type":"pong","seq":1}`)
	<-entered
	began := time.Now()
	h.stop()
	if took := time.Since(began); took > 5*time.Second {
		t.Errorf("%v", took)
	}
}

func TestARequestEndsWhenThePluginStops(t *testing.T) {
	errs := make(chan error, 1)
	h := start(t, Plugin{Start: func(host *Host) error {
		err := host.Notify("x")
		errs <- err
		return err
	}})
	h.receive()
	h.stop()
	if err := <-errs; err != ErrStopped {
		t.Error(err)
	}
}

func TestRequestsOfSeveralGoroutinesGetTheirOwnAnswers(t *testing.T) {
	var all sync.WaitGroup
	all.Add(1)
	h := start(t, Plugin{Start: func(host *Host) error {
		for i := range 20 {
			all.Add(1)
			go func() {
				defer all.Done()
				err := host.Store(fmt.Sprintf("k%d", i), "v")
				if want := i%2 == 1; errors.Is(err, ErrOverQuota) != want {
					t.Errorf("%d: %v", i, err)
				}
			}()
		}
		all.Done()
		return nil
	}})
	var replies []string
	for range 20 {
		var request struct {
			ID   int
			Call struct{ Key string }
		}
		body, _ := h.receive()
		if err := json.Unmarshal([]byte(body), &request); err != nil {
			t.Fatal(err)
		}
		outcome := `"done"`
		if strings.ContainsAny(request.Call.Key[len(request.Call.Key)-1:], "13579") {
			outcome = `{"refused":"over-quota"}`
		}
		replies = append(replies, fmt.Sprintf(`{"type":"reply","id":%d,"outcome":%s}`, request.ID, outcome))
	}
	slices.Reverse(replies)
	for _, reply := range replies {
		h.send(reply)
	}
	all.Wait()
	h.stop()
}

func TestWhatEndsAPluginSaysWhy(t *testing.T) {
	h := start(t, Plugin{Start: func(*Host) error { return errors.New("no key") }})
	h.expect(`{"type":"log","text":"Start failed: no key"}`)
	if err := h.end(); err == nil || err.Error() != "openrecord: Start failed: no key" {
		t.Error(err)
	}

	h = start(t, Plugin{Tick: func(*Host) error { panic("oh") }})
	h.send(`{"type":"ping","seq":1}`)
	h.expect(`{"type":"pong","seq":1}`)
	h.expect(`{"type":"log","text":"a handler panicked: oh"}`)
	if err := h.end(); err == nil || !strings.Contains(err.Error(), "oh") {
		t.Error(err)
	}

	h = start(t, Plugin{Settings: []Setting{Toggle{Key: "Bad"}}})
	if body, _ := h.receive(); !strings.Contains(body, `\"Bad\"`) {
		t.Error(body)
	}
	if err := h.end(); !errors.Is(err, ErrInvalid) {
		t.Error(err)
	}

	h = start(t, Plugin{})
	h.send(`{"type":"reply","id":1,"outcome":"done"}`)
	if err := h.end(); err == nil {
		t.Error("a reply to nothing")
	}

	h = start(t, Plugin{})
	h.send(`{"type":"filter-frame","seq":7,"instance":2,"time_us":30,"width":2,"height":2,"bytes":8}`)
	if err := h.end(); !errors.Is(err, errMalformed) {
		t.Error(err)
	}
}

func TestOpenRecordClosingIsNoError(t *testing.T) {
	stopped := false
	h := start(t, Plugin{Stop: func(*Host) { stopped = true }})
	h.in.Close()
	if err := h.end(); err != nil || !stopped {
		t.Errorf("%v, %v", err, stopped)
	}
	if rest, _ := io.ReadAll(h.out); len(rest) != 0 {
		t.Errorf("%q", rest)
	}
}

func TestAHostOutOfTurnIsRefused(t *testing.T) {
	plugin := Plugin{ID: "org.example.test", Version: "1.0.0"}
	for body, want := range map[string]string{
		``:                        "before Open Record said hello",
		`{"type":"ping","seq":1}`: "not hello",
		strings.Replace(hello, `"protocol":1`, `"protocol":2`, 1):  "speaks protocol 2",
		strings.Replace(hello, `example.test`, `example.other`, 1): `"org.example.other" in plugin.json`,
	} {
		var in, out bytes.Buffer
		if body != "" {
			in.Write(framed(body))
		}
		if err := serve(plugin, &in, &out); err == nil || !strings.Contains(err.Error(), want) || out.Len() != 0 {
			t.Errorf("%s: %v, %q", body, err, out.Bytes())
		}
	}
	if err := serve(Plugin{}, nil, nil); err == nil {
		t.Error("a plugin without a name")
	}
}

func TestTextsAndKeysKeepTheRules(t *testing.T) {
	for text, want := range map[string]bool{
		"Scene changed": true, strings.Repeat("é", 256): true,
		"": false, strings.Repeat("a", 257): false, "two\nlines": false, "a\tb": false, "\xFF": false, "a\u0085": false,
	} {
		if isText(text) != want {
			t.Errorf("%q", text)
		}
	}
	for text, want := range map[string]bool{
		"": true, "Goal\n12 of 50": true, strings.Repeat("é", 1024): true,
		strings.Repeat("é", 1025): false, "a\tb": false, "a\x1b[0m": false,
	} {
		if isWidgetText(text) != want {
			t.Errorf("%q", text)
		}
	}
	for key, want := range map[string]bool{
		"counter.v1_a-b": true, strings.Repeat("k", 64): true, "console": true, "com0": true,
		"": false, strings.Repeat("k", 65): false, "Upper": false, "../escape": false, "a/b": false, "..": false,
		".hidden": false, "-flag": false, "nul": false, "con.json": false, "com1.txt": false, "lpt9": false, "name.": false,
	} {
		if isKey(key) != want {
			t.Errorf("%q", key)
		}
	}
	if got := logLine(" a\nb\xFF" + strings.Repeat("é", 300)); got != "a b\uFFFD"+strings.Repeat("é", 252) {
		t.Errorf("%q", got)
	}
}

func TestSettingsKeepTheRules(t *testing.T) {
	en := Label{"en": "Text"}
	all := []Option{{"all", en}}
	if err := checkSettings([]Setting{Choice{"a-1_b", en, all, "all"}, Image{"logo", en}}); err != nil {
		t.Error(err)
	}
	for i, bad := range [][]Setting{
		{nil},
		{Toggle{Key: "", Label: en}},
		{Toggle{Key: "a.b", Label: en}},
		{Toggle{Key: strings.Repeat("k", 33), Label: en}},
		{Toggle{Key: "a", Label: en}, Image{Key: "a", Label: en}},
		{Toggle{Key: "a", Label: Label{"fr": "Seul"}}},
		{Toggle{Key: "a", Label: Label{"en": " "}}},
		{Toggle{Key: "a", Label: Label{"en": strings.Repeat("é", 65)}}},
		{Choice{"a", en, nil, "all"}},
		{Choice{"a", en, all, "other"}},
		{Choice{"a", en, append(all, all...), "all"}},
		{Choice{"a", en, []Option{{"all", nil}}, "all"}},
		make([]Setting, 17),
	} {
		if err := checkSettings(bad); !errors.Is(err, ErrInvalid) {
			t.Errorf("%d: %v", i, err)
		}
	}
}

func TestALoopOfLogLinesDoesNotFloodOpenRecord(t *testing.T) {
	var out bytes.Buffer
	s := newSession(Plugin{}, nil, &out)
	for range 10_000 {
		s.host.Log("again")
	}
	if n := bytes.Count(out.Bytes(), []byte("again")); n != logsPerMinute {
		t.Errorf("%d lines", n)
	}
}

func TestPrintsDoNotReachTheProtocol(t *testing.T) {
	if os.Stdout == protocolOut || os.Stdout != os.Stderr {
		t.Error("standard output is still the protocol's")
	}
}
