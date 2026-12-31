package openrecord

import (
	"bytes"
	"encoding/binary"
	"errors"
	"io"
	"math"
	"slices"
	"strings"
	"testing"
	"time"
)

// framed is body as it crosses the pipe, with the raw bytes that follow it.
func framed(body string, payload ...byte) []byte {
	out := binary.LittleEndian.AppendUint32(nil, uint32(len(body)))
	return append(append(out, body...), payload...)
}

func decoded(t *testing.T, body string) hostMessage {
	t.Helper()
	var m hostMessage
	if err := m.decode([]byte(body)); err != nil {
		t.Fatalf("%s: %v", body, err)
	}
	return m
}

func TestEveryMessageIsRead(t *testing.T) {
	m := decoded(t, `{"type":"hello","protocol":1,"host_api":"0.1.3","plugin_id":"a.b","granted":["notify","storage"]}`)
	if m.kind != kindHello || m.protocol != 1 || m.hostAPI != "0.1.3" || m.pluginID != "a.b" ||
		!slices.Equal(m.granted, []string{"notify", "storage"}) {
		t.Errorf("hello: %+v", m)
	}
	if m = decoded(t, `{"type":"ping","seq":7}`); m.kind != kindPing || m.seq != 7 {
		t.Errorf("ping: %+v", m)
	}
	if m = decoded(t, `{"type":"reply","id":3,"outcome":"done"}`); m.kind != kindReply || m.seq != 3 || m.refusal != "" {
		t.Errorf("reply: %+v", m)
	}
	for _, refusal := range []Refusal{ErrNotGranted, ErrOverQuota, ErrInvalid, ErrFailed} {
		m = decoded(t, `{"type":"reply","id":3,"outcome":{"refused":"`+string(refusal)+`"}}`)
		if m.refusal != refusal {
			t.Errorf("reply: %+v", m)
		}
	}
	if m = decoded(t, `{"type":"draw-frame","seq":1,"time_us":5}`); m.number != 0 || m.time != 5*time.Microsecond {
		t.Errorf("draw-frame: %+v", m)
	}
	if m = decoded(t, `{"type":"draw-frame","seq":1,"time_us":5,"picture":4}`); m.number != 4 {
		t.Errorf("draw-frame: %+v", m)
	}
	m = decoded(t, `{"type":"picture-settings","picture":2,"settings":{"logo":"a \"b\"\u00e9","name":"true"}}`)
	if m.number != 2 || m.settings["logo"] != `a "b"é` || !m.settings.On("name") {
		t.Errorf("picture-settings: %+v", m)
	}
	m = decoded(t, `{"type":"viewers","platforms":[{"platform":"twitch","state":"live","viewers":12},{"platform":"kick","state":"offline"}]}`)
	if !slices.Equal(m.platforms, []Audience{{"twitch", Live, 12}, {"kick", Offline, 0}}) {
		t.Errorf("viewers: %+v", m)
	}
	m = decoded(t, `{"type":"process-audio","seq":2,"sample_rate":48000,"channels":2,"instance":3,"bytes":8}`)
	if m.seq != 2 || m.sampleRate != 48_000 || m.channels != 2 || m.number != 3 || m.bytes != 8 {
		t.Errorf("process-audio: %+v", m)
	}
	m = decoded(t, `{"type":"filter-frame","seq":2,"instance":3,"time_us":9,"width":2,"height":1,"bytes":8}`)
	if m.width != 2 || m.height != 1 || m.number != 3 {
		t.Errorf("filter-frame: %+v", m)
	}
	m = decoded(t, `{"type":"stream-start","video":{"codec":"h264","width":1920,"height":1080,"fps_num":60,"fps_den":1,"framing":"annex-b","config":"0164"},"audio":[{"codec":"aac","sample_rate":48000,"channels":2,"config":"1190"}]}`)
	video := StreamVideo{"h264", 1920, 1080, 60, 1, "annex-b", "0164"}
	if m.stream.Video != video || !slices.Equal(m.stream.Audio, []StreamAudio{{"aac", 48_000, 2, "1190"}}) {
		t.Errorf("stream-start: %+v", m)
	}
	m = decoded(t, `{"type":"packet","pts_us":7,"dts_us":-5,"keyframe":true,"bytes":3}`)
	if m.isAudio || m.pts != 7*time.Microsecond || m.dts != -5*time.Microsecond || !m.keyframe {
		t.Errorf("packet: %+v", m)
	}
	if m = decoded(t, `{"type":"packet","audio_track":0,"pts_us":7,"dts_us":5,"keyframe":false,"bytes":3}`); !m.isAudio {
		t.Errorf("packet: %+v", m)
	}
	m = decoded(t, `{"type":"spectrum","listener":1,"time_us":5,"peak":[1,65535],"rms":[0,2],"bands":[3],"wave":[]}`)
	if h := m.live.heard; h.Listener != 1 || m.time != 5*time.Microsecond || !slices.Equal(h.Peak, []uint16{1, 65535}) || !slices.Equal(h.Bands, []uint16{3}) {
		t.Errorf("spectrum: %+v", h)
	}
	m = decoded(t, `{"type":"now-playing","playing":{"player":"P","title":"T","artist":"A","album":"B","playing":true,"position_ms":1500,"duration_ms":0,"at_us":7},"art_bytes":4}`)
	if want := (Playing{"P", "T", "A", "B", true, 1500 * time.Millisecond, 0, 7 * time.Microsecond}); *m.live.playing != want || m.live.artBytes != 4 {
		t.Errorf("now-playing: %+v", m.live)
	}
	if m = decoded(t, `{"type":"now-playing","art_bytes":0}`); m.live.playing != nil {
		t.Errorf("now-playing: %+v", m.live)
	}
	m = decoded(t, `{"type":"inputs","time_us":1,"events":[{"what":"key","code":"KeyA","down":true},{"what":"move","dx":-3,"dy":4},{"what":"button","button":2,"down":false},{"what":"wheel","dy":-120},{"what":"pad-button","pad":1,"button":"south","down":true},{"what":"pad-axis","pad":0,"axis":"lx","value":-32768}]}`)
	if want := []Input{{What: "key", Code: "KeyA", Down: true}, {What: "move", DX: -3, DY: 4}, {What: "button", Button: 2}, {What: "wheel", DY: -120},
		{What: "pad-button", Pad: 1, PadButton: "south", Down: true}, {What: "pad-axis", Axis: "lx", Value: -32768}}; !slices.Equal(m.live.inputs, want) {
		t.Errorf("inputs: %+v", m.live.inputs)
	}
	if m = decoded(t, `{"type":"inputs-paused","paused":true}`); !m.live.paused {
		t.Errorf("inputs-paused: %+v", m.live)
	}
	if m = decoded(t, `{"type":"action","action":"start"}`); m.live.action != "start" {
		t.Errorf("action: %+v", m.live)
	}
	if m = decoded(t, `{"type":"scenes","active":"Game","names":["Game","Break"]}`); m.live.active != "Game" || len(m.live.names) != 2 {
		t.Errorf("scenes: %+v", m.live)
	}
	for body, kind := range map[string]kind{
		`{"type":"scenes","names":[]}`:             kindScenes,
		`{"type":"shutdown"}`:                      kindShutdown,
		`{"type":"stream-end"}`:                    kindStreamEnd,
		`{"type":"end-picture","picture":2}`:       kindEndPicture,
		`{"type":"end-audio","instance":2}`:        kindEndAudio,
		`{"type":"end-filter","instance":2}`:       kindEndFilter,
		`{"type":"make-sound","seq":4,"ms":20}`:    kindMakeSound,
		" {\"seq\" : 1 ,\n\t\"type\" : \"ping\"} ": kindPing,
	} {
		if m := decoded(t, body); m.kind != kind {
			t.Errorf("%s: %+v", body, m)
		}
	}
}

func TestWhatIsNotAMessageIsRefused(t *testing.T) {
	for _, body := range []string{
		`not json`, `[]`, `{}`, `null`, `"ping"`, `["ping",1]`,
		"\xEF\xBB\xBF" + `{"type":"shutdown"}`,
		"\xFF\xFE",
		"{\"type\":\"picture-settings\",\"picture\":1,\"settings\":{\"a\":\"\xFF\"}}",
		`{"type":"unknown"}`,
		`{"type":"pong","seq":1}`,
		`{"type":"shutdown","extra":1}`,
		`{"type":"shutdown","seq":1}`,
		`{"type":"shutdown"} {}`,
		`{"type":"shutdown"`,
		`{"type":"ping"}`,
		`{"type":"ping","Seq":1}`,
		`{"type":"ping","seq":1,"seq":2}`,
		`{"type":"ping","type":"ping","seq":1}`,
		`{"type":"ping","seq":-1}`,
		`{"type":"ping","seq":1.0}`,
		`{"type":"ping","seq":1e2}`,
		`{"type":"ping","seq":"1"}`,
		`{"type":"ping","seq":null}`,
		`{"type":"ping","seq":[1]}`,
		`{"type":"ping","seq":18446744073709551616}`,
		`{"type":"make-sound","seq":1,"ms":4294967296}`,
		`{"type":"end-filter","instance":null}`,
		`{"type":"process-audio","seq":2,"sample_rate":48000,"channels":256,"bytes":8}`,
		`{"type":"packet","pts_us":9223372036854775808,"dts_us":0,"keyframe":true,"bytes":3}`,
		`{"type":"packet","pts_us":1,"dts_us":0,"keyframe":1,"bytes":3}`,
		`{"type":"reply","id":1,"outcome":"refused"}`,
		`{"type":"reply","id":1,"outcome":{}}`,
		`{"type":"reply","id":1,"outcome":{"refused":"other"}}`,
		`{"type":"reply","id":1,"outcome":{"refused":"failed","why":1}}`,
		`{"type":"hello","protocol":1,"host_api":"0.1.0","plugin_id":"a.b","granted":[1]}`,
		`{"type":"picture-settings","picture":1,"settings":{"a":true}}`,
		`{"type":"picture-settings","picture":1,"settings":{"a":"1","a":"2"}}`,
		`{"type":"viewers","platforms":[{"platform":"kick","state":"asleep"}]}`,
		`{"type":"viewers","platforms":[{"platform":"kick"}]}`,
		`{"type":"viewers","platforms":[["kick","live",1]]}`,
		`{"type":"stream-start","video":{"codec":"h264"},"audio":[]}`,
		`{"type":"spectrum","listener":1,"time_us":5,"peak":[65536],"rms":[],"bands":[],"wave":[]}`,
		`{"type":"spectrum","listener":1,"time_us":5,"peak":[],"rms":[],"bands":[]}`,
		`{"type":"inputs","time_us":1,"events":[{"what":"key","code":"KeyA"}]}`,
		`{"type":"inputs","time_us":1,"events":[{"what":"key","code":"KeyA","down":true,"dx":1}]}`,
		`{"type":"inputs","time_us":1,"events":[{"what":"button","button":"south","down":true}]}`,
		`{"type":"inputs","time_us":1,"events":[{"what":"smell"}]}`,
		`{"type":"now-playing","playing":{"title":"T"},"art_bytes":0}`,
		`{"type":"action"}`,
		`{"type":"scenes","names":[1]}`,
	} {
		var m hostMessage
		if err := m.decode([]byte(body)); !errors.Is(err, errMalformed) {
			t.Errorf("%q: %v, %+v", body, err, m)
		}
	}
}

func TestNumbersKeepEveryDigit(t *testing.T) {
	if m := decoded(t, `{"type":"ping","seq":18446744073709551615}`); m.seq != math.MaxUint64 {
		t.Errorf("%d", m.seq)
	}
	// A float would make it ...992.
	if m := decoded(t, `{"type":"ping","seq":9007199254740993}`); m.seq != 9007199254740993 {
		t.Errorf("%d", m.seq)
	}
	m := decoded(t, `{"type":"packet","pts_us":9223372036854775807,"dts_us":-9223372036854775807,"keyframe":true,"bytes":3}`)
	if m.pts <= 0 || m.dts >= 0 {
		t.Errorf("a time too long turned over: %v %v", m.pts, m.dts)
	}
	var out bytes.Buffer
	w := frameWriter{to: &out}
	if err := w.answer("pong", math.MaxUint64); err != nil {
		t.Fatal(err)
	}
	if want := framed(`{"type":"pong","seq":18446744073709551615}`); !bytes.Equal(out.Bytes(), want) {
		t.Errorf("%q", out.Bytes())
	}
}

func TestABadLengthIsRefused(t *testing.T) {
	read := func(stream []byte) error {
		var m hostMessage
		return (&frameReader{from: bytes.NewReader(stream)}).next(&m)
	}
	if err := read(nil); err != io.EOF {
		t.Errorf("a clean end: %v", err)
	}
	if err := read([]byte{1, 0}); err != errTruncated {
		t.Errorf("half a length: %v", err)
	}
	if err := read([]byte{4, 0, 0, 0}); err != errTruncated {
		t.Errorf("no body: %v", err)
	}
	if err := read(framed(`{"type":"shutdown"}`)[:20]); err != errTruncated {
		t.Errorf("half a body: %v", err)
	}
	if err := read([]byte{0, 0, 0, 0}); err != errEmpty {
		t.Errorf("empty: %v", err)
	}
	if err := read([]byte{1, 0, 1, 0}); err == nil || !strings.Contains(err.Error(), "65537") {
		t.Errorf("too large: %v", err)
	}
}

func TestAFrameOfExactlyTheMostIsReadAndOneMoreIsNotWritten(t *testing.T) {
	const start, end = `{"type":"picture-settings","picture":1,"settings":{"a":"`, `"}}`
	value := strings.Repeat("x", maxFrameBytes-len(start)-len(end))
	reader := frameReader{from: bytes.NewReader(framed(start + value + end))}
	var m hostMessage
	if err := reader.next(&m); err != nil || m.settings["a"] != value {
		t.Errorf("%v", err)
	}
	var out bytes.Buffer
	w := frameWriter{to: &out}
	if err := w.message(make([]byte, maxFrameBytes+1)); !errors.Is(err, ErrInvalid) || out.Len() != 0 {
		t.Errorf("%v, %d bytes", err, out.Len())
	}
	if err := w.message(make([]byte, maxFrameBytes)); err != nil || out.Len() != 4+maxFrameBytes {
		t.Errorf("%v, %d bytes", err, out.Len())
	}
}

func TestErrorsNeverRepeatTheMessage(t *testing.T) {
	var m hostMessage
	if err := m.decode([]byte(`{"type":"secret-marker"}`)); strings.Contains(err.Error(), "secret") {
		t.Error(err)
	}
}

func TestSizesKeepTheirLimits(t *testing.T) {
	for size, want := range map[[2]int]bool{
		{64, 36}: true, {3840, 2160}: true, {2160, 3840}: true,
		{0, 1}: false, {1, -1}: false, {3841, 1}: false, {3840, 2161}: false, {math.MaxInt, math.MaxInt}: false,
	} {
		if _, ok := pictureBytes(size[0], size[1]); ok != want {
			t.Errorf("a picture of %v: %v", size, ok)
		}
	}
	for size, want := range map[[2]int]bool{{1920, 1080}: true, {1080, 1920}: true, {1920, 1081}: false, {1921, 1}: false} {
		if _, ok := filterBytes(size[0], size[1]); ok != want {
			t.Errorf("a filtered picture of %v: %v", size, ok)
		}
	}
	for block, want := range map[[2]int]bool{
		{2, 480 * 8}: true, {8, 8192 * 32}: true,
		{0, 4}: false, {9, 36}: false, {2, 0}: false, {2, 4}: false, {2, 9}: false, {1, 8193 * 4}: false,
	} {
		if ok := isBlock(block[0], block[1]); ok != want {
			t.Errorf("a block of %v: %v", block, ok)
		}
	}
	for sound, want := range map[[3]int]int{
		{48_000, 2, 20}: 1920, {44_100, 1, 20}: 882, {192_000, 8, 20}: 30720,
		{7_999, 1, 20}: 0, {192_001, 1, 20}: 0, {11_025, 1, 20}: 0, {48_000, 0, 20}: 0, {48_000, 9, 20}: 0, {48_000, 2, 0}: 0, {48_000, 2, 1000}: 0,
	} {
		if count, ok := soundSamples(sound[0], sound[1], sound[2]); ok != (want > 0) || ok && count != want {
			t.Errorf("sound of %v: %d, %v", sound, count, ok)
		}
	}
}

func TestSamplesAreNeverNaN(t *testing.T) {
	var payload []byte
	for _, sample := range []float64{1, -0.5, math.NaN(), math.Inf(1), math.Inf(-1), 0.25} {
		payload = binary.LittleEndian.AppendUint32(payload, math.Float32bits(float32(sample)))
	}
	samples := make([]float32, 6)
	readSamples(samples, payload)
	if !slices.Equal(samples, []float32{1, -0.5, 0, 0, 0, 0.25}) {
		t.Error(samples)
	}
}

func TestABlockOfSoundAllocatesNothing(t *testing.T) {
	stream := framed(`{"type":"process-audio","seq":2,"sample_rate":48000,"channels":2,"instance":3,"bytes":3840}`, make([]byte, 3840)...)
	from := bytes.NewReader(nil)
	s := newSession(Plugin{Audio: func(_ *Host, block *Block) error {
		for i := range block.Samples {
			block.Samples[i] *= 0.5
		}
		return nil
	}}, nil, io.Discard)
	s.in.from = from
	var m hostMessage
	var e event
	once := func() {
		from.Reset(stream)
		if err := s.in.next(&m); err != nil {
			t.Fatal(err)
		}
		if err := s.take(&m); err != nil {
			t.Fatal(err)
		}
		if !s.pop(&e) {
			t.Fatal("no event")
		}
		if err := s.handle(&e); err != nil {
			t.Fatal(err)
		}
		s.sound.put(e.payload)
	}
	once()
	if allocations := testing.AllocsPerRun(100, once); allocations != 0 {
		t.Errorf("%v allocations for a block", allocations)
	}
}

func FuzzDecode(f *testing.F) {
	f.Add([]byte(`{"type":"reply","id":1,"outcome":{"refused":"failed"}}`))
	f.Add([]byte(`{"type":"packet","audio_track":null,"pts_us":-1,"dts_us":0,"keyframe":true,"bytes":3}`))
	f.Add([]byte(`{"type":"viewers","platforms":[{"platform":"a\\\"","state":"live"}]}`))
	f.Fuzz(func(t *testing.T, body []byte) {
		var m hostMessage
		if m.decode(body) == nil && m.kind == 0 {
			t.Error("a message of no kind")
		}
	})
}
