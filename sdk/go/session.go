package openrecord

import (
	"bufio"
	"errors"
	"fmt"
	"io"
	"os"
	"runtime/debug"
	"slices"
	"sync"
	"time"
)

const (
	// stopTime is what the plugin has to end once it is asked to: Open
	// Record waits half a second for its goodbye.
	stopTime = 400 * time.Millisecond
	// drainTime is the part of it for what came before: the last packets of
	// a stream and its end. The rest is for Stop.
	drainTime = 250 * time.Millisecond
	// The packets that may wait for the handler. Past them no more is read
	// until it took some, so that Open Record sees a plugin that is behind
	// on the stream and leaves pictures out.
	maxQueuedPackets = 256
	maxQueuedBytes   = 16 * 1024 * 1024
	// reportEvery is the time between two errors of handlers in the log.
	reportEvery = time.Second
)

// event is what a handler is to be called for.
type event struct {
	message hostMessage
	payload []byte
}

// session is one connection with Open Record.
//
// One goroutine reads: it answers heartbeats, hands replies to who waits for
// them and queues the rest. Another calls the handlers. Both, and those of the
// plugin, write through out.
type session struct {
	plugin Plugin
	host   *Host
	in     frameReader
	out    frameWriter

	mu          sync.Mutex
	changed     *sync.Cond
	queue       []event
	head        int
	tickWaits   bool
	packets     int
	packetBytes int
	replies     map[uint64]chan error
	lastID      uint64
	stopping    bool
	drainUntil  time.Time

	// Written before ending is closed, read after.
	cause error
	// asked says that Open Record asked the plugin to stop.
	asked  bool
	ending chan struct{}
	// worked is closed once no handler will be called any more.
	worked chan struct{}

	pixels, sound, data pool

	// Of the goroutine that calls the handlers.
	values     map[uint32]Values
	initial    Values
	samples    []float32
	block      Block
	frame      Frame
	packet     Packet
	rate       int
	channels   int
	reportedAt time.Time
}

func newSession(plugin Plugin, in io.Reader, out io.Writer) *session {
	s := &session{
		plugin:   plugin,
		in:       frameReader{from: bufio.NewReaderSize(in, maxFrameBytes)},
		out:      frameWriter{to: out},
		replies:  map[uint64]chan error{},
		ending:   make(chan struct{}),
		worked:   make(chan struct{}),
		pixels:   pool{most: 2},
		sound:    pool{most: 8},
		data:     pool{most: 16},
		values:   map[uint32]Values{},
		initial:  Values{},
		rate:     48_000,
		channels: 2,
	}
	s.changed = sync.NewCond(&s.mu)
	s.host = &Host{session: s}
	return s
}

// greet waits for hello and answers welcome.
func (s *session) greet() error {
	var hello hostMessage
	switch err := s.in.next(&hello); {
	case errors.Is(err, io.EOF):
		return errors.New("openrecord: the connection closed before Open Record said hello")
	case err != nil:
		return fmt.Errorf("openrecord: %w", err)
	case hello.kind != kindHello:
		return errors.New("openrecord: the first message is not hello")
	case hello.protocol != protocolVersion:
		return fmt.Errorf("openrecord: Open Record speaks protocol %d, and this kit protocol %d", hello.protocol, protocolVersion)
	case hello.pluginID != s.plugin.ID:
		return fmt.Errorf("openrecord: the id is %q in plugin.json and %q in Plugin.ID", hello.pluginID, s.plugin.ID)
	}
	s.host.granted, s.host.api = hello.granted, hello.hostAPI
	body := fmt.Appendf(nil, `{"type":"welcome","protocol":%d,"plugin_id":%s,"plugin_version":%s}`,
		protocolVersion, quoted(s.plugin.ID), quoted(s.plugin.Version))
	if err := s.out.message(body); err != nil {
		return fmt.Errorf("openrecord: %w", err)
	}
	return nil
}

// read takes what Open Record sends until the plugin ends.
func (s *session) read() {
	var m hostMessage
	for {
		if err := s.in.next(&m); err != nil {
			if errors.Is(err, io.EOF) {
				err = nil // Open Record closed.
			}
			s.end(err, false)
			return
		}
		var err error
		switch m.kind {
		case kindPing:
			err = s.out.answer("pong", m.seq)
			s.tick()
		case kindReply:
			if !s.reply(m.seq, m.refusal) {
				err = errors.New("Open Record answered a request that was not made")
			}
		case kindShutdown:
			s.end(nil, true)
			return
		case kindHello:
			err = errors.New("Open Record said hello twice")
		default:
			err = s.take(&m)
		}
		if err != nil {
			s.end(err, false)
			return
		}
	}
}

// take queues a message for the handlers, with the bytes that follow it.
func (s *session) take(m *hostMessage) error {
	bytes, ok := m.payload()
	if !ok {
		return errMalformed
	}
	if m.kind == kindPacket || m.kind == kindInputs {
		s.waitForRoom(bytes)
	}
	var payload []byte
	from := s.poolOf(m.kind)
	if from != nil {
		payload = from.get(bytes)
	} else if bytes > 0 {
		payload = make([]byte, bytes) // The plugin may keep it.
	}
	if payload != nil {
		if err := s.in.fill(payload); err != nil {
			return err
		}
	}
	s.push(event{*m, payload})
	return nil
}

func (s *session) poolOf(kind kind) *pool {
	switch kind {
	case kindProcessAudio:
		return &s.sound
	case kindFilterFrame:
		return &s.pixels
	case kindPacket:
		return &s.data
	}
	return nil
}

// waitForRoom waits until the queue may hold a packet of so many bytes. While
// a request waits for its answer it does not: the answer is behind the packet.
func (s *session) waitForRoom(bytes int) {
	s.mu.Lock()
	defer s.mu.Unlock()
	full := func() bool {
		return s.packets >= maxQueuedPackets || s.packets > 0 && s.packetBytes+bytes > maxQueuedBytes
	}
	for full() && len(s.replies) == 0 && !s.stopping {
		s.changed.Wait()
	}
}

func (s *session) push(e event) {
	s.mu.Lock()
	defer s.mu.Unlock()
	if s.replaces(e) {
		return
	}
	if s.head > 0 && len(s.queue) == cap(s.queue) {
		// Move what waits to the front instead of growing for ever.
		n := copy(s.queue, s.queue[s.head:])
		clear(s.queue[n:])
		s.queue, s.head = s.queue[:n], 0
	}
	s.queue = append(s.queue, e)
	if e.message.kind == kindPacket || e.message.kind == kindInputs {
		s.packets++
		s.packetBytes += len(e.payload)
	}
	s.changed.Broadcast()
}

// tick queues a tick, unless one waits already.
func (s *session) tick() {
	if s.plugin.Tick == nil {
		return
	}
	s.mu.Lock()
	waits := s.tickWaits
	s.tickWaits = true
	s.mu.Unlock()
	if !waits {
		s.push(event{message: hostMessage{kind: kindPing}})
	}
}

// pop waits for the next event. There is none once the plugin is stopping and
// what came before is dealt with, or its time is over.
func (s *session) pop(into *event) bool {
	s.mu.Lock()
	defer s.mu.Unlock()
	for s.head == len(s.queue) && !s.stopping {
		s.changed.Wait()
	}
	if s.head == len(s.queue) || s.stopping && !time.Now().Before(s.drainUntil) {
		return false
	}
	*into = s.queue[s.head]
	s.queue[s.head] = event{}
	if s.head++; s.head == len(s.queue) {
		s.queue, s.head = s.queue[:0], 0
	}
	switch into.message.kind {
	case kindPing:
		s.tickWaits = false
	case kindPacket, kindInputs:
		s.packets--
		s.packetBytes -= len(into.payload)
		s.changed.Broadcast()
	}
	return true
}

// end stops the session, once: with the error that broke it, or without one
// when Open Record asked for it or closed.
func (s *session) end(cause error, asked bool) {
	s.mu.Lock()
	defer s.mu.Unlock()
	if s.stopping {
		return
	}
	s.stopping = true
	s.cause, s.asked = cause, asked
	if cause == nil {
		s.drainUntil = time.Now().Add(drainTime)
	}
	for id, waits := range s.replies {
		waits <- ErrStopped
		delete(s.replies, id)
	}
	s.changed.Broadcast()
	close(s.ending)
}

// expect makes room for the answer to a new request.
func (s *session) expect() (uint64, <-chan error, error) {
	s.mu.Lock()
	defer s.mu.Unlock()
	if s.stopping {
		return 0, nil, ErrStopped
	}
	s.lastID++
	answer := make(chan error, 1)
	s.replies[s.lastID] = answer
	s.changed.Broadcast()
	return s.lastID, answer, nil
}

// answered forgets a request, answered or not sent.
func (s *session) answered(id uint64) {
	s.mu.Lock()
	defer s.mu.Unlock()
	delete(s.replies, id)
}

func (s *session) reply(id uint64, refusal Refusal) bool {
	s.mu.Lock()
	defer s.mu.Unlock()
	waits, ok := s.replies[id]
	if !ok {
		return false
	}
	delete(s.replies, id)
	if refusal != "" {
		waits <- refusal
	} else {
		waits <- nil
	}
	return true
}

// work calls the handlers, one at a time.
func (s *session) work() {
	defer close(s.worked)
	defer func() {
		if cause := recover(); cause != nil {
			fmt.Fprintf(os.Stderr, "%v\n%s", cause, debug.Stack())
			err := fmt.Errorf("a handler panicked: %v", cause)
			s.host.Log(err.Error())
			s.end(err, false)
		}
	}()
	if err := s.start(); err != nil && !errors.Is(err, ErrStopped) {
		err = fmt.Errorf("Start failed: %w", err)
		s.host.Log(err.Error())
		s.end(err, false)
	}
	var e event
	for s.pop(&e) {
		if err := s.handle(&e); err != nil {
			s.end(err, false)
		}
		if from := s.poolOf(e.message.kind); from != nil {
			from.put(e.payload)
		}
	}
	if s.plugin.Stop != nil {
		s.plugin.Stop(s.host)
	}
}

func (s *session) start() error {
	for _, setting := range s.plugin.Settings {
		s.initial[setting.name()] = setting.initial()
	}
	if len(s.plugin.Settings) > 0 {
		s.report("the settings", s.host.OfferSettings(s.plugin.Settings))
	}
	if s.plugin.Start == nil {
		return nil
	}
	return s.plugin.Start(s.host)
}

// report writes the error of a handler in the log, one a second at most.
func (s *session) report(what string, err error) {
	if err == nil || errors.Is(err, ErrStopped) {
		return
	}
	if now := time.Now(); s.reportedAt.IsZero() || now.Sub(s.reportedAt) >= reportEvery {
		s.reportedAt = now
		s.host.Log(what + ": " + err.Error())
	}
}

// handle calls the handler of e and answers. The error is one of the
// connection.
func (s *session) handle(e *event) error {
	m, p := &e.message, &s.plugin
	switch m.kind {
	case kindPing:
		s.report("Tick", p.Tick(s.host))
	case kindDrawFrame:
		return s.draw(m)
	case kindPictureSettings:
		s.values[m.number] = m.settings
	case kindEndPicture:
		delete(s.values, m.number)
		if p.PictureEnd != nil {
			p.PictureEnd(s.host, m.number)
		}
	case kindProcessAudio:
		return s.audio(m, e.payload)
	case kindEndAudio:
		if p.AudioEnd != nil {
			p.AudioEnd(s.host, m.number)
		}
	case kindMakeSound:
		return s.makeSound(m)
	case kindFilterFrame:
		return s.filter(m, e.payload)
	case kindEndFilter:
		if p.FilterEnd != nil {
			p.FilterEnd(s.host, m.number)
		}
	case kindViewers:
		if p.Viewers != nil {
			s.report("Viewers", p.Viewers(s.host, m.platforms))
		}
	case kindStreamStart:
		if p.StreamStart != nil {
			s.report("StreamStart", p.StreamStart(s.host, m.stream))
		}
	case kindPacket:
		if p.Packet != nil {
			s.packet = Packet{
				IsAudio: m.isAudio, AudioTrack: m.audioTrack,
				PTS: m.pts, DTS: m.dts, Keyframe: m.keyframe, Data: e.payload,
			}
			s.report("Packet", p.Packet(s.host, &s.packet))
		}
	case kindStreamEnd:
		if p.StreamEnd != nil {
			s.report("StreamEnd", p.StreamEnd(s.host))
		}
	default:
		s.handleLive(e)
	}
	return nil
}

func (s *session) draw(m *hostMessage) error {
	if s.plugin.Draw == nil {
		return s.out.answer("no-frame", m.seq)
	}
	settings, ok := s.values[m.number]
	if !ok {
		settings = s.initial
	}
	picture, err := s.plugin.Draw(s.host, Ask{Picture: m.number, Time: m.time, Settings: settings})
	if err == nil && picture != nil {
		size, ok := pictureBytes(picture.Width, picture.Height)
		if ok && size == len(picture.RGBA) {
			return s.out.picture(m.seq, picture)
		}
		err = fmt.Errorf("a picture of %d x %d with %d bytes: it is at most 3840 x 2160, with 4 bytes for each pixel",
			picture.Width, picture.Height, len(picture.RGBA))
	}
	s.report("Draw", err)
	return s.out.answer("no-frame", m.seq)
}

func (s *session) audio(m *hostMessage, payload []byte) error {
	if s.plugin.Audio == nil {
		return s.out.raw("audio-block", m.seq, payload)
	}
	count := len(payload) / sampleBytes
	s.samples = slices.Grow(s.samples[:0], count)[:count]
	readSamples(s.samples, payload)
	s.block = Block{Instance: m.number, SampleRate: m.sampleRate, Channels: m.channels, Samples: s.samples}
	err := s.plugin.Audio(s.host, &s.block)
	if err == nil && len(s.block.Samples) == count {
		return s.out.samples("audio-block", m.seq, 0, 0, s.block.Samples)
	}
	if err == nil {
		err = fmt.Errorf("the block came with %d samples and goes back with %d", count, len(s.block.Samples))
	}
	s.report("Audio", err)
	return s.out.raw("audio-block", m.seq, payload)
}

func (s *session) makeSound(m *hostMessage) error {
	var sound Sound
	var err error
	if s.plugin.Sound != nil {
		sound, err = s.plugin.Sound(s.host, SoundAsk{Ms: m.ms})
	}
	if err == nil && len(sound.Samples) > 0 {
		count, ok := soundSamples(sound.SampleRate, sound.Channels, m.ms)
		if ok && count == len(sound.Samples) {
			s.rate, s.channels = sound.SampleRate, sound.Channels
			return s.out.samples("sound-block", m.seq, s.rate, s.channels, sound.Samples)
		}
		err = fmt.Errorf("%d samples for %d ms of %d channels at %d a second, which take %d",
			len(sound.Samples), m.ms, sound.Channels, sound.SampleRate, count)
	}
	s.report("Sound", err)
	return s.out.samples("sound-block", m.seq, s.rate, s.channels, nil)
}

func (s *session) filter(m *hostMessage, payload []byte) error {
	if s.plugin.Filter != nil {
		s.frame = Frame{Instance: m.number, Time: m.time, Width: m.width, Height: m.height, RGBA: payload}
		err := s.plugin.Filter(s.host, &s.frame)
		if err == nil && len(s.frame.RGBA) == len(payload) {
			return s.out.raw("filtered-frame", m.seq, s.frame.RGBA)
		}
		if err == nil {
			err = fmt.Errorf("the picture came with %d bytes and goes back with %d", len(payload), len(s.frame.RGBA))
		}
		s.report("Filter", err)
	}
	return s.out.raw("filtered-frame", m.seq, payload)
}

// pool keeps a few buffers to be used again.
type pool struct {
	mu   sync.Mutex
	most int
	free [][]byte
}

func (p *pool) get(size int) []byte {
	p.mu.Lock()
	defer p.mu.Unlock()
	for i, buffer := range p.free {
		if cap(buffer) >= size {
			last := len(p.free) - 1
			p.free[i], p.free[last] = p.free[last], nil
			p.free = p.free[:last]
			return buffer[:size]
		}
	}
	if len(p.free) == p.most {
		p.free = p.free[:0] // All too small: others take their place.
		clear(p.free[:p.most])
	}
	return make([]byte, size)
}

func (p *pool) put(buffer []byte) {
	p.mu.Lock()
	defer p.mu.Unlock()
	if len(p.free) < p.most {
		p.free = append(p.free, buffer)
	}
}
