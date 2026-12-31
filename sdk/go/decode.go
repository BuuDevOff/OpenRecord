package openrecord

import (
	"encoding/json"
	"math"
	"time"
	"unicode/utf8"
)

// The kinds of message Open Record sends.
type kind uint8

const (
	kindHello kind = iota + 1
	kindPing
	kindReply
	kindShutdown
	kindDrawFrame
	kindPictureSettings
	kindEndPicture
	kindViewers
	kindProcessAudio
	kindEndAudio
	kindFilterFrame
	kindEndFilter
	kindMakeSound
	kindStreamStart
	kindPacket
	kindStreamEnd
	kindSpectrum
	kindNowPlaying
	kindInputs
	kindInputsPaused
	kindAction
	kindScenes
)

// hostMessage is one message from Open Record: the fields of its kind.
type hostMessage struct {
	kind       kind
	protocol   int
	hostAPI    string
	pluginID   string
	granted    []string
	seq        uint64 // Also the id of a reply.
	refusal    Refusal
	time       time.Duration
	number     uint32 // The picture or the instance.
	settings   Values
	platforms  []Audience
	sampleRate int
	channels   int
	width      int
	height     int
	ms         int
	bytes      int
	stream     Stream
	isAudio    bool
	audioTrack int
	pts, dts   time.Duration
	keyframe   bool
	live       *live // Of the messages of host API 0.1.4.
}

// field is a set of fields.
type field uint64

const (
	fieldType field = 1 << iota
	fieldProtocol
	fieldHostAPI
	fieldPluginID
	fieldGranted
	fieldSeq
	fieldID
	fieldOutcome
	fieldTime
	fieldPicture
	fieldInstance
	fieldSettings
	fieldPlatforms
	fieldSampleRate
	fieldChannels
	fieldWidth
	fieldHeight
	fieldMs
	fieldBytes
	fieldVideo
	fieldAudio
	fieldAudioTrack
	fieldPTS
	fieldDTS
	fieldKeyframe
	fieldListener
	fieldPeak
	fieldRMS
	fieldBands
	fieldWave
	fieldPlaying
	fieldArtBytes
	fieldEvents
	fieldPaused
	fieldAction
	fieldActive
	fieldNames
)

// add puts one more field in the set, unless it is there already.
func (f *field) add(one field) bool {
	if *f&one != 0 {
		return false
	}
	*f |= one
	return true
}

// fields gives the fields a message of this kind has, and those it may have.
func (k kind) fields() (needed, allowed field) {
	var optional field
	switch k {
	case kindHello:
		needed = fieldProtocol | fieldHostAPI | fieldPluginID | fieldGranted
	case kindPing:
		needed = fieldSeq
	case kindReply:
		needed = fieldID | fieldOutcome
	case kindDrawFrame:
		needed, optional = fieldSeq|fieldTime, fieldPicture
	case kindPictureSettings:
		needed = fieldPicture | fieldSettings
	case kindEndPicture:
		needed = fieldPicture
	case kindViewers:
		needed = fieldPlatforms
	case kindProcessAudio:
		needed, optional = fieldSeq|fieldSampleRate|fieldChannels|fieldBytes, fieldInstance
	case kindEndAudio, kindEndFilter:
		needed = fieldInstance
	case kindFilterFrame:
		needed = fieldSeq | fieldInstance | fieldTime | fieldWidth | fieldHeight | fieldBytes
	case kindMakeSound:
		needed = fieldSeq | fieldMs
	case kindStreamStart:
		needed = fieldVideo | fieldAudio
	case kindPacket:
		needed, optional = fieldPTS|fieldDTS|fieldKeyframe|fieldBytes, fieldAudioTrack
	case kindSpectrum:
		needed = fieldListener | fieldTime | fieldPeak | fieldRMS | fieldBands | fieldWave
	case kindNowPlaying:
		needed, optional = fieldArtBytes, fieldPlaying
	case kindInputs:
		needed = fieldTime | fieldEvents
	case kindInputsPaused:
		needed = fieldPaused
	case kindAction:
		needed = fieldAction
	case kindScenes:
		needed, optional = fieldNames, fieldActive
	}
	needed |= fieldType
	return needed, needed | optional
}

func kindOf(name []byte) kind {
	switch string(name) {
	case "hello":
		return kindHello
	case "ping":
		return kindPing
	case "reply":
		return kindReply
	case "shutdown":
		return kindShutdown
	case "draw-frame":
		return kindDrawFrame
	case "picture-settings":
		return kindPictureSettings
	case "end-picture":
		return kindEndPicture
	case "viewers":
		return kindViewers
	case "process-audio":
		return kindProcessAudio
	case "end-audio":
		return kindEndAudio
	case "filter-frame":
		return kindFilterFrame
	case "end-filter":
		return kindEndFilter
	case "make-sound":
		return kindMakeSound
	case "stream-start":
		return kindStreamStart
	case "packet":
		return kindPacket
	case "stream-end":
		return kindStreamEnd
	case "spectrum":
		return kindSpectrum
	case "now-playing":
		return kindNowPlaying
	case "inputs":
		return kindInputs
	case "inputs-paused":
		return kindInputsPaused
	case "action":
		return kindAction
	case "scenes":
		return kindScenes
	}
	return 0
}

// decode reads body, one JSON object. It refuses what the protocol does not
// define: a message or a field it does not know, a field twice, missing or of
// another type, and anything around the object. encoding/json lets most of
// that pass, so it only checks the grammar here. A message with neither text
// nor list allocates nothing.
func (m *hostMessage) decode(body []byte) error {
	*m = hostMessage{}
	if !utf8.Valid(body) || !json.Valid(body) {
		return errMalformed
	}
	at := cursor{body: body}
	var seen field
	ok := at.object(func(key []byte) bool { return m.field(&at, &seen, key) })
	needed, allowed := m.kind.fields()
	if !ok || m.kind == 0 || seen&needed != needed || seen&^allowed != 0 {
		return errMalformed
	}
	return nil
}

func (m *hostMessage) field(at *cursor, seen *field, key []byte) bool {
	switch string(key) {
	case "type":
		name, ok := at.raw()
		m.kind = kindOf(name)
		return ok && seen.add(fieldType)
	case "protocol":
		return seen.add(fieldProtocol) && at.int(&m.protocol, math.MaxUint32)
	case "host_api":
		return seen.add(fieldHostAPI) && at.text(&m.hostAPI)
	case "plugin_id":
		return seen.add(fieldPluginID) && at.text(&m.pluginID)
	case "granted":
		return seen.add(fieldGranted) && at.list(func() bool {
			var name string
			ok := at.text(&name)
			m.granted = append(m.granted, name)
			return ok
		})
	case "seq":
		return seen.add(fieldSeq) && at.uint(&m.seq, math.MaxUint64)
	case "id":
		return seen.add(fieldID) && at.uint(&m.seq, math.MaxUint64)
	case "outcome":
		return seen.add(fieldOutcome) && m.outcome(at)
	case "time_us":
		return seen.add(fieldTime) && at.since(&m.time)
	case "picture":
		return seen.add(fieldPicture) && m.optionalNumber(at, kindDrawFrame)
	case "instance":
		return seen.add(fieldInstance) && m.optionalNumber(at, kindProcessAudio)
	case "settings":
		return seen.add(fieldSettings) && m.values(at)
	case "platforms":
		return seen.add(fieldPlatforms) && at.list(func() bool { return m.platform(at) })
	case "sample_rate":
		return seen.add(fieldSampleRate) && at.int(&m.sampleRate, math.MaxUint32)
	case "channels":
		return seen.add(fieldChannels) && at.int(&m.channels, math.MaxUint8)
	case "width":
		return seen.add(fieldWidth) && at.int(&m.width, math.MaxUint32)
	case "height":
		return seen.add(fieldHeight) && at.int(&m.height, math.MaxUint32)
	case "ms":
		return seen.add(fieldMs) && at.int(&m.ms, math.MaxUint32)
	case "bytes":
		return seen.add(fieldBytes) && at.int(&m.bytes, math.MaxUint32)
	case "video":
		return seen.add(fieldVideo) && m.stream.Video.read(at)
	case "audio":
		return seen.add(fieldAudio) && at.list(func() bool {
			var track StreamAudio
			ok := track.read(at)
			m.stream.Audio = append(m.stream.Audio, track)
			return ok
		})
	case "audio_track":
		if !seen.add(fieldAudioTrack) || at.null() {
			return true
		}
		m.isAudio = true
		return at.int(&m.audioTrack, math.MaxUint8)
	case "pts_us":
		return seen.add(fieldPTS) && at.duration(&m.pts)
	case "dts_us":
		return seen.add(fieldDTS) && at.duration(&m.dts)
	case "keyframe":
		return seen.add(fieldKeyframe) && at.bool(&m.keyframe)
	}
	return m.liveField(at, seen, key)
}

// optionalNumber reads the picture or the instance, which a message of kind
// lenient may give as null.
func (m *hostMessage) optionalNumber(at *cursor, lenient kind) bool {
	if m.kind == lenient && at.null() {
		return true
	}
	var number uint64
	ok := at.uint(&number, math.MaxUint32)
	m.number = uint32(number)
	return ok
}

func (m *hostMessage) outcome(at *cursor) bool {
	if name, ok := at.raw(); ok {
		return string(name) == "done"
	}
	return at.object(func(key []byte) bool {
		var why string
		if string(key) != "refused" || m.refusal != "" || !at.text(&why) {
			return false
		}
		m.refusal = Refusal(why)
		switch m.refusal {
		case ErrNotGranted, ErrOverQuota, ErrInvalid, ErrFailed:
			return true
		}
		return false
	}) && m.refusal != ""
}

func (m *hostMessage) values(at *cursor) bool {
	m.settings = Values{}
	return at.object(func(key []byte) bool {
		var value string
		_, twice := m.settings[string(key)]
		ok := !twice && at.text(&value)
		m.settings[string(key)] = value
		return ok
	})
}

func (m *hostMessage) platform(at *cursor) bool {
	const platform, state, viewers field = 1, 2, 4
	var one Audience
	var seen field
	ok := at.object(func(key []byte) bool {
		switch string(key) {
		case "platform":
			return seen.add(platform) && at.text(&one.Platform)
		case "state":
			var name string
			ok := seen.add(state) && at.text(&name)
			one.State = OnAir(name)
			return ok && (one.State == Live || one.State == Offline || one.State == Unknown)
		case "viewers":
			return seen.add(viewers) && (at.null() || at.uint(&one.Viewers, math.MaxUint64))
		}
		return false
	})
	m.platforms = append(m.platforms, one)
	return ok && seen&(platform|state) == platform|state
}

func (v *StreamVideo) read(at *cursor) bool {
	var seen field
	return at.object(func(key []byte) bool {
		switch string(key) {
		case "codec":
			return seen.add(1) && at.text(&v.Codec)
		case "width":
			return seen.add(2) && at.int(&v.Width, math.MaxUint32)
		case "height":
			return seen.add(4) && at.int(&v.Height, math.MaxUint32)
		case "fps_num":
			return seen.add(8) && at.int(&v.FPSNum, math.MaxUint32)
		case "fps_den":
			return seen.add(16) && at.int(&v.FPSDen, math.MaxUint32)
		case "framing":
			return seen.add(32) && at.text(&v.Framing)
		case "config":
			return seen.add(64) && at.text(&v.Config)
		}
		return false
	}) && seen == 127
}

func (a *StreamAudio) read(at *cursor) bool {
	var seen field
	return at.object(func(key []byte) bool {
		switch string(key) {
		case "codec":
			return seen.add(1) && at.text(&a.Codec)
		case "sample_rate":
			return seen.add(2) && at.int(&a.SampleRate, math.MaxUint32)
		case "channels":
			return seen.add(4) && at.int(&a.Channels, math.MaxUint8)
		case "config":
			return seen.add(8) && at.text(&a.Config)
		}
		return false
	}) && seen == 15
}

// cursor goes through JSON whose grammar was checked. Each method reads one
// value and says whether it is of its type; it stays in place when it is not.
type cursor struct {
	body []byte
	at   int
}

// peek gives the next byte that is not a space, or 0 at the end.
func (c *cursor) peek() byte {
	for ; c.at < len(c.body); c.at++ {
		switch b := c.body[c.at]; b {
		case ' ', '\t', '\r', '\n':
		default:
			return b
		}
	}
	return 0
}

func (c *cursor) skip(b byte) bool {
	if c.peek() != b {
		return false
	}
	c.at++
	return true
}

// object calls field with each key; it reads the value.
func (c *cursor) object(field func(key []byte) bool) bool {
	if !c.skip('{') {
		return false
	}
	for !c.skip('}') {
		c.skip(',')
		key, ok := c.raw()
		if !ok || !c.skip(':') || !field(key) {
			return false
		}
	}
	return true
}

// list calls item for each item; it reads it.
func (c *cursor) list(item func() bool) bool {
	if !c.skip('[') {
		return false
	}
	for !c.skip(']') {
		c.skip(',')
		if !item() {
			return false
		}
	}
	return true
}

// raw reads a string as it is written. No name of the protocol is escaped.
func (c *cursor) raw() ([]byte, bool) {
	if c.peek() != '"' {
		return nil, false
	}
	start := c.at + 1
	end := start
	for c.body[end] != '"' {
		if c.body[end] == '\\' {
			end++
		}
		end++
	}
	c.at = end + 1
	return c.body[start:end], true
}

func (c *cursor) text(into *string) bool {
	raw, ok := c.raw()
	if !ok {
		return false
	}
	for _, b := range raw {
		if b == '\\' {
			return json.Unmarshal(c.body[c.at-len(raw)-2:c.at], into) == nil
		}
	}
	*into = string(raw)
	return true
}

func (c *cursor) word(word string) bool {
	c.peek()
	if len(c.body)-c.at < len(word) || string(c.body[c.at:c.at+len(word)]) != word {
		return false
	}
	c.at += len(word)
	return true
}

func (c *cursor) null() bool { return c.word("null") }

func (c *cursor) bool(into *bool) bool {
	*into = c.word("true")
	return *into || c.word("false")
}

// uint reads a whole number up to most, written without sign, point or
// exponent.
func (c *cursor) uint(into *uint64, most uint64) bool {
	c.peek()
	start := c.at
	var value uint64
	for ; c.at < len(c.body) && '0' <= c.body[c.at] && c.body[c.at] <= '9'; c.at++ {
		digit := uint64(c.body[c.at] - '0')
		if value > (most-digit)/10 {
			return false
		}
		value = value*10 + digit
	}
	*into = value
	if c.at == start || c.at == len(c.body) {
		return false
	}
	next := c.body[c.at]
	return next != '.' && next != 'e' && next != 'E'
}

func (c *cursor) int(into *int, most uint64) bool {
	var value uint64
	ok := c.uint(&value, min(most, math.MaxInt))
	*into = int(value)
	return ok
}

// since reads microseconds that only go up.
func (c *cursor) since(into *time.Duration) bool {
	var value uint64
	ok := c.uint(&value, math.MaxUint64)
	*into = microseconds(int64(min(value, math.MaxInt64)))
	return ok
}

// duration reads microseconds that may be negative.
func (c *cursor) duration(into *time.Duration) bool {
	negative := c.skip('-')
	var value uint64
	ok := c.uint(&value, math.MaxInt64)
	if negative {
		*into = microseconds(-int64(value))
	} else {
		*into = microseconds(int64(value))
	}
	return ok
}

// microseconds is n of them, or the 292 years a duration holds at most.
func microseconds(n int64) time.Duration {
	const most = math.MaxInt64 / int64(time.Microsecond)
	return time.Duration(max(-most, min(n, most))) * time.Microsecond
}
