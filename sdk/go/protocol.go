package openrecord

import (
	"encoding/binary"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"math"
	"strconv"
	"sync"
)

// The limits of protocol 1.
const (
	protocolVersion = 1
	maxFrameBytes   = 64 * 1024
	maxPacketBytes  = 8 * 1024 * 1024
	maxSide         = 3840
	maxPictureBytes = 3840 * 2160 * 4
	maxFilterLong   = 1920
	maxFilterShort  = 1080
	maxBlockSamples = 8192
	maxChannels     = 8
	sampleBytes     = 4
	minRate         = 8_000
	maxRate         = 192_000
)

var (
	errTruncated = errors.New("the connection ended inside a message")
	errEmpty     = errors.New("a message is empty")
	errMalformed = errors.New("Open Record sent something that is not a message of protocol 1")
)

// pictureBytes is the size of a picture, if a plugin may send one.
func pictureBytes(width, height int) (int, bool) {
	if width < 1 || height < 1 || width > maxSide || height > maxSide {
		return 0, false
	}
	bytes := width * height * 4
	return bytes, bytes <= maxPictureBytes
}

// filterBytes is the size of a picture, if one may be handed over to be
// filtered.
func filterBytes(width, height int) (int, bool) {
	bytes, ok := pictureBytes(width, height)
	return bytes, ok && max(width, height) <= maxFilterLong && min(width, height) <= maxFilterShort
}

// isBlock says whether bytes hold whole samples of each channel, within the
// limits of a block.
func isBlock(channels, bytes int) bool {
	if channels < 1 || channels > maxChannels || bytes < 1 {
		return false
	}
	frame := channels * sampleBytes
	return bytes%frame == 0 && bytes/frame <= maxBlockSamples
}

// soundSamples is how many samples make ms milliseconds, if a plugin may
// give them.
func soundSamples(rate, channels, ms int) (int, bool) {
	if rate < minRate || rate > maxRate || ms < 1 || ms > math.MaxUint16 || rate*ms%1000 != 0 {
		return 0, false
	}
	samples := rate * ms / 1000 * channels
	return samples, isBlock(channels, samples*sampleBytes)
}

// payload is how many raw bytes follow the message, if it keeps the limits.
func (m *hostMessage) payload() (int, bool) {
	switch m.kind {
	case kindProcessAudio:
		return m.bytes, isBlock(m.channels, m.bytes)
	case kindFilterFrame:
		whole, ok := filterBytes(m.width, m.height)
		return m.bytes, ok && whole == m.bytes
	case kindPacket:
		return m.bytes, m.bytes >= 1 && m.bytes <= maxPacketBytes
	case kindNowPlaying:
		return m.live.artBytes, m.live.artBytes <= maxArtBytes
	default:
		return 0, true
	}
}

// frameReader reads messages. Its buffer is used again for each.
type frameReader struct {
	from   io.Reader
	header [4]byte
	body   []byte
}

// next reads one message into m. It returns io.EOF when the connection ends
// between two messages. The length is checked before the body is read.
func (r *frameReader) next(m *hostMessage) error {
	if _, err := io.ReadFull(r.from, r.header[:]); err != nil {
		return cutShort(err)
	}
	length := binary.LittleEndian.Uint32(r.header[:])
	if length == 0 {
		return errEmpty
	}
	if length > maxFrameBytes {
		return fmt.Errorf("a message announces %d bytes, more than the %d of the protocol", length, maxFrameBytes)
	}
	if cap(r.body) < int(length) {
		r.body = make([]byte, max(int(length), 1024))
	}
	r.body = r.body[:length]
	if err := r.fill(r.body); err != nil {
		return err
	}
	return m.decode(r.body)
}

// fill reads the raw bytes that follow a message.
func (r *frameReader) fill(payload []byte) error {
	_, err := io.ReadFull(r.from, payload)
	if errors.Is(err, io.EOF) {
		return errTruncated
	}
	return cutShort(err)
}

func cutShort(err error) error {
	if errors.Is(err, io.ErrUnexpectedEOF) {
		return errTruncated
	}
	return err
}

// frameWriter writes whole messages, one at a time, from any goroutine. Its
// buffer is used again for each.
type frameWriter struct {
	mu    sync.Mutex
	to    io.Writer
	buf   []byte
	ended bool
}

// message writes one message.
func (w *frameWriter) message(body []byte) error {
	w.mu.Lock()
	defer w.mu.Unlock()
	w.begin()
	w.buf = append(w.buf, body...)
	return w.send(nil)
}

func (w *frameWriter) begin() { w.buf = append(w.buf[:0], 0, 0, 0, 0) }

// number adds a field that is a number. Every name is one of the protocol's.
func (w *frameWriter) number(name string, value uint64) {
	w.buf = append(w.buf, `,"`...)
	w.buf = append(w.buf, name...)
	w.buf = append(w.buf, `":`...)
	w.buf = strconv.AppendUint(w.buf, value, 10)
}

func (w *frameWriter) kind(kind string, seq uint64) {
	w.begin()
	w.buf = append(w.buf, `{"type":"`...)
	w.buf = append(w.buf, kind...)
	w.buf = append(w.buf, '"')
	w.number("seq", seq)
}

// close ends the body and writes its length before it.
func (w *frameWriter) close() error {
	length := len(w.buf) - 4
	if length > maxFrameBytes {
		return fmt.Errorf("%w: the message takes %d bytes, more than the %d of the protocol", ErrInvalid, length, maxFrameBytes)
	}
	binary.LittleEndian.PutUint32(w.buf, uint32(length))
	return nil
}

// send writes the body in buf, then payload.
func (w *frameWriter) send(payload []byte) error {
	if err := w.close(); err != nil {
		return err
	}
	if err := w.flush(); err != nil || len(payload) == 0 {
		return err
	}
	_, err := w.to.Write(payload)
	return err
}

func (w *frameWriter) flush() error {
	if w.ended {
		return ErrStopped
	}
	_, err := w.to.Write(w.buf)
	return err
}

// answer writes a message that holds nothing but the seq it answers.
func (w *frameWriter) answer(kind string, seq uint64) error {
	w.mu.Lock()
	defer w.mu.Unlock()
	w.kind(kind, seq)
	w.buf = append(w.buf, '}')
	return w.send(nil)
}

func (w *frameWriter) picture(seq uint64, picture *Picture) error {
	w.mu.Lock()
	defer w.mu.Unlock()
	w.kind("video-frame", seq)
	w.number("width", uint64(picture.Width))
	w.number("height", uint64(picture.Height))
	w.number("bytes", uint64(len(picture.RGBA)))
	w.buf = append(w.buf, '}')
	return w.send(picture.RGBA)
}

// raw writes an answer of as many bytes as were given.
func (w *frameWriter) raw(kind string, seq uint64, payload []byte) error {
	w.mu.Lock()
	defer w.mu.Unlock()
	w.kind(kind, seq)
	w.number("bytes", uint64(len(payload)))
	w.buf = append(w.buf, '}')
	return w.send(payload)
}

// samples writes a block of sound: its own when rate is not 0.
func (w *frameWriter) samples(kind string, seq uint64, rate, channels int, samples []float32) error {
	w.mu.Lock()
	defer w.mu.Unlock()
	w.kind(kind, seq)
	if rate != 0 {
		w.number("sample_rate", uint64(rate))
		w.number("channels", uint64(channels))
	}
	w.number("bytes", uint64(len(samples)*sampleBytes))
	w.buf = append(w.buf, '}')
	if err := w.close(); err != nil {
		return err
	}
	for _, sample := range samples {
		w.buf = binary.LittleEndian.AppendUint32(w.buf, math.Float32bits(sample))
	}
	return w.flush()
}

// goodbye writes the last message: nothing is written after it.
func (w *frameWriter) goodbye() {
	_ = w.message([]byte(`{"type":"goodbye"}`)) // Nobody is left to tell.
	w.mu.Lock()
	w.ended = true
	w.mu.Unlock()
}

// readSamples puts the samples of payload in into. One that is not a finite
// number is silence.
func readSamples(into []float32, payload []byte) {
	for i := range into {
		bits := binary.LittleEndian.Uint32(payload[i*sampleBytes:])
		if bits&0x7f80_0000 == 0x7f80_0000 {
			bits = 0
		}
		into[i] = math.Float32frombits(bits)
	}
}

// quoted is text as JSON.
func quoted(text string) []byte {
	body, _ := json.Marshal(text) // A string always has a form.
	return body
}
