//! The loop between Open Record and a script: each message becomes one
//! call, and what the script answers goes back.

use std::collections::BTreeMap;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use openrecord_plugins::manifest::ScriptLanguage;
use openrecord_plugins::protocol::{
    is_text, write_frame, Outcome, PluginMessage, MAX_WIDGET_CHARS,
};
use openrecord_plugins::sdk::{self, Draw, PluginSession, SdkError, SoundWanted};

use crate::clock::Clock;
use crate::event::{Answer, Engine, Event, Fault};
use crate::files::Files;
use crate::host::{Host, Link, Over};
use crate::{js, lua, settings, Asked};

/// The rate and the channels of a silence.
const SILENCE: (u32, u8) = (48_000, 2);

/// How a script ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    /// Open Record asked it to stop, or went away.
    Asked,
    /// It failed: Open Record was told why, if it still listened.
    Failed,
}

/// The pipe to Open Record, also written by the thread that ends a script
/// that does not return.
struct Output<W: Write>(Arc<Mutex<BufWriter<W>>>);

impl<W: Write> Write for Output<W> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let mut output = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        output.write(bytes)
    }

    fn write_all(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        let mut output = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        output.write_all(bytes)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        let mut output = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        output.flush()
    }
}

/// Run the script `asked` for against the host at `input` and `output`,
/// with `working_dir` as the folder it was started in.
///
/// A script that does not return ends the whole process.
pub fn run<R, W>(asked: &Asked, working_dir: &Path, input: R, output: W) -> Ended
where
    R: Read + 'static,
    W: Write + Send + 'static,
{
    let Ok((manifest, files)) = Files::open(&asked.package) else {
        return Ended::Failed;
    };
    let (id, version) = (manifest.id.to_string(), manifest.version.to_string());
    let output = Arc::new(Mutex::new(BufWriter::new(output)));
    // Welcome comes before the script is read, so that its first error is
    // told as one.
    let connected = PluginSession::connect(
        BufReader::new(input),
        Output(Arc::clone(&output)),
        &id,
        &version,
    );
    let Ok(mut session) = connected else {
        return Ended::Failed;
    };
    session.say_goodbye_myself();
    let clock = Clock::default();
    let watched = clock.watch(move |reason| {
        let reason = Fault::new(reason).as_str().to_owned();
        let mut output = output.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = write_frame(&mut *output, &PluginMessage::Failed { reason });
        // The script's thread is inside the engine and never comes back.
        std::process::exit(1);
    });
    if watched.is_err() {
        return Ended::Failed;
    }
    let link = Rc::new(Link::new(
        session,
        Rc::new(files),
        clock,
        (id, version),
        working_dir.to_path_buf(),
    ));
    let memory = usize::try_from(manifest.limits.memory_bytes).unwrap_or(usize::MAX);
    let failed = serve(&link, &asked.entry, memory).err();
    let mut session = link.session.borrow_mut();
    match (link.over.get(), failed) {
        (Some(Over::Asked), _) => {
            let _ = session.goodbye();
            Ended::Asked
        }
        (Some(Over::Closed), _) | (None, None) => Ended::Asked,
        (None, Some(fault)) => {
            debug_assert!(is_text(fault.as_str()));
            let _ = session.fail(fault.as_str());
            Ended::Failed
        }
    }
}

fn load(host: Rc<dyn Host>, entry: &str, memory: usize) -> Result<Box<dyn Engine>, Fault> {
    match ScriptLanguage::of(entry) {
        Some(ScriptLanguage::JavaScript) => Ok(Box::new(js::Js::load(host, entry, memory)?)),
        Some(ScriptLanguage::Lua) => Ok(Box::new(lua::LuaScript::load(host, entry, memory)?)),
        None => Err(Fault::new("the entry is neither a .js nor a .lua file")),
    }
}

/// See [`crate::check`].
pub(crate) fn check(folder: &Path, entry: &str) -> Result<(), String> {
    let (_, files) = Files::open(folder)?;
    let files = Rc::new(files);
    match ScriptLanguage::of(entry) {
        Some(ScriptLanguage::JavaScript) => js::check(&files, entry),
        Some(ScriptLanguage::Lua) => lua::check(&files, entry),
        None => Err(Fault::new("the entry is neither a .js nor a .lua file")),
    }
    .map_err(|fault| fault.to_string())
}

/// Load the script and call it until the connection is over.
fn serve<R, W>(link: &Rc<Link<R, W>>, entry: &str, memory: usize) -> Result<(), Fault>
where
    R: Read + 'static,
    W: Write + 'static,
{
    let engine = load(Rc::clone(link) as Rc<dyn Host>, entry, memory)?;
    // Never taken down: what a script left to run as its memory goes would
    // hold up the end of the process, which frees it all.
    let engine = std::mem::ManuallyDrop::new(engine);
    let mut server = Server {
        link,
        engine: engine.as_ref(),
        text: String::new(),
        settings: BTreeMap::new(),
        asked_at: (Instant::now(), 0),
    };
    server.offer_settings()?;
    server.offer_actions()?;
    server.tell(Event::Start)?;
    while link.over.get().is_none() {
        let event = link.session.borrow_mut().next_event();
        match event {
            Ok(sdk::Event::Shutdown) => link.over.set(Some(Over::Asked)),
            Ok(sdk::Event::Closed) | Err(_) => link.over.set(Some(Over::Closed)),
            Ok(event) => server.on(event)?,
        }
    }
    if link.over.get() == Some(Over::Asked) {
        // Its last call, whose errors change nothing any more.
        let _ = server.tell(Event::Stop);
    }
    Ok(())
}

struct Server<'a, R, W> {
    link: &'a Link<R, W>,
    engine: &'a dyn Engine,
    /// The text shown in place of the pictures; empty when there is none.
    text: String,
    /// The settings of the pictures that have some.
    settings: BTreeMap<u32, BTreeMap<String, String>>,
    /// The time of the last picture asked for, and when it was.
    asked_at: (Instant, u64),
}

impl<R: Read, W: Write> Server<'_, R, W> {
    fn on(&mut self, event: sdk::Event) -> Result<(), Fault> {
        match event {
            sdk::Event::Tick(_) => {
                self.tell(Event::Tick)?;
                self.draw_text_again()
            }
            sdk::Event::Draw(draw) => self.draw(draw),
            sdk::Event::PictureSettings { picture, settings } => {
                self.settings.insert(picture, settings);
                Ok(())
            }
            sdk::Event::PictureEnd(picture) => {
                self.settings.remove(&picture);
                self.tell(Event::PictureEnd(picture))
            }
            sdk::Event::Viewers(platforms) => {
                self.tell(Event::Viewers(platforms))?;
                self.draw_text_again()
            }
            sdk::Event::NowPlaying { playing, art } => {
                self.tell(Event::NowPlaying { playing, art })?;
                self.draw_text_again()
            }
            sdk::Event::Action(action) => {
                self.tell(Event::Action(action))?;
                self.draw_text_again()
            }
            sdk::Event::Scenes { active, names } => {
                self.tell(Event::Scenes { active, names })?;
                self.draw_text_again()
            }
            sdk::Event::Audio(block) => self.audio(block),
            sdk::Event::AudioEnd(instance) => self.tell(Event::AudioEnd(instance)),
            sdk::Event::Filter(picture) => self.filter(picture),
            sdk::Event::FilterEnd(instance) => self.tell(Event::FilterEnd(instance)),
            sdk::Event::MakeSound(wanted) => self.sound(wanted),
            sdk::Event::StreamStart { video, audio } => {
                self.tell(Event::StreamStart { video, audio })
            }
            sdk::Event::Packet(packet) => self.tell(Event::Packet(packet)),
            sdk::Event::StreamEnd => self.tell(Event::StreamEnd),
            sdk::Event::Spectrum(heard) => self.tell(Event::Spectrum(heard)),
            // `Shutdown` and `Closed`, taken by the loop, and what a script
            // has no function for.
            _ => Ok(()),
        }
    }

    /// Call the script for an event that has no answer, if it has a
    /// function for it.
    fn tell(&self, event: Event) -> Result<(), Fault> {
        if self.engine.takes(&event) {
            self.engine.call(event, &mut |_| {})?;
        }
        Ok(())
    }

    /// What was sent, unless the connection is over or a size was wrong:
    /// `wrong` says it.
    fn sent(
        &self,
        sent: Result<(), SdkError>,
        wrong: impl FnOnce() -> String,
    ) -> Result<(), Fault> {
        match sent {
            Ok(()) => {}
            Err(SdkError::WrongSize) => return Err(Fault::new(&wrong())),
            Err(SdkError::Shutdown) => self.link.over.set(Some(Over::Asked)),
            Err(_) => self.link.over.set(Some(Over::Closed)),
        }
        Ok(())
    }

    fn offer_settings(&self) -> Result<(), Fault> {
        let Some(written) = self.engine.list("settings")? else {
            return Ok(());
        };
        let settings = settings::read(written)?;
        if settings.is_empty() {
            return Ok(());
        }
        let offered = self.link.session.borrow_mut().offer_settings(settings);
        if let Ok(Outcome::Refused(_)) = offered {
            return Err(Fault::new(
                "settings: they need the permission video-source",
            ));
        }
        self.sent(offered.map(drop), String::new)
    }

    fn offer_actions(&self) -> Result<(), Fault> {
        let Some(written) = self.engine.list("actions")? else {
            return Ok(());
        };
        let actions = settings::read_actions(written)?;
        if actions.is_empty() {
            return Ok(());
        }
        let offered = self.link.session.borrow_mut().offer_actions(actions);
        if let Ok(Outcome::Refused(_)) = offered {
            return Err(Fault::new(
                "actions: they need the permission hotkeys and host API 0.1.4",
            ));
        }
        self.sent(offered.map(drop), String::new)
    }

    fn draw(&mut self, draw: Draw) -> Result<(), Fault> {
        self.asked_at = (Instant::now(), draw.time_us);
        let event = Event::Draw {
            picture: draw.picture,
            time_us: draw.time_us,
            settings: self
                .settings
                .get(&draw.picture)
                .cloned()
                .unwrap_or_default(),
        };
        self.drawn(event, Some(draw))
    }

    /// While a text is shown Open Record asks for no picture: the script is
    /// asked here, as often as it is told that a second passed.
    fn draw_text_again(&mut self) -> Result<(), Fault> {
        if self.text.is_empty() || self.link.over.get().is_some() {
            return Ok(());
        }
        let (at, time_us) = self.asked_at;
        let since = u64::try_from(at.elapsed().as_micros()).unwrap_or(0);
        let event = Event::Draw {
            picture: 0,
            time_us: time_us.saturating_add(since),
            settings: BTreeMap::new(),
        };
        self.drawn(event, None)
    }

    /// Have the script draw for `event` and show it: as the answer to
    /// `draw` if Open Record asked.
    fn drawn(&mut self, event: Event, mut draw: Option<Draw>) -> Result<(), Fault> {
        let mut sent = Ok(());
        let mut size = (0, 0, 0);
        let (link, text) = (self.link, &mut self.text);
        let mut answer = |answer: Answer<'_>| {
            let mut session = link.session.borrow_mut();
            let shown = match answer {
                Answer::Text(new) => shown_text(new),
                Answer::Picture { .. } => String::new(),
                _ => text.clone(),
            };
            if shown != *text {
                sent = session.show_text(&shown).map(drop);
                *text = shown;
            }
            let Some(draw) = draw.take().filter(|_| sent.is_ok()) else {
                return;
            };
            sent = if let Answer::Picture {
                width,
                height,
                rgba,
            } = answer
            {
                size = (width, height, rgba.len());
                session.frame(draw, width, height, rgba)
            } else {
                session.no_frame(draw)
            };
        };
        if self.engine.takes(&event) {
            self.engine.call(event, &mut answer)?;
        } else {
            answer(Answer::Nothing);
        }
        let (width, height, bytes) = size;
        self.sent(sent, || {
            format!("draw: a picture of {width} x {height} has 4 bytes for each pixel, at most 3840 x 2160 of them; rgba has {bytes} bytes")
        })
    }

    fn audio(&self, mut block: sdk::Block) -> Result<(), Fault> {
        let event = Event::Audio {
            instance: block.instance,
            sample_rate: block.sample_rate,
            channels: block.channels,
            samples: std::mem::take(&mut block.samples),
        };
        let (mut block, mut sent) = (Some(block), Ok(()));
        let mut answer = |answer: Answer<'_>| {
            if let (Some(block), Answer::Samples(samples)) = (block.take(), answer) {
                sent = self.link.session.borrow_mut().audio_with(block, samples);
            }
        };
        if self.engine.takes(&event) {
            self.engine.call(event, &mut answer)?;
        } else if let Event::Audio { samples, .. } = event {
            answer(Answer::Samples(&samples));
        }
        self.sent(sent, || {
            "audio: samples must keep as many values as it was given".to_owned()
        })
    }

    fn filter(&self, mut picture: sdk::Picture) -> Result<(), Fault> {
        let rgba = std::mem::take(&mut picture.rgba);
        let (instance, time_us) = (picture.instance, picture.time_us);
        let (width, height) = (picture.width, picture.height);
        let event = Event::Filter {
            instance,
            time_us,
            width,
            height,
            rgba,
        };
        let (mut picture, mut sent) = (Some(picture), Ok(()));
        let mut answer = |answer: Answer<'_>| {
            if let (Some(picture), Answer::Pixels(rgba)) = (picture.take(), answer) {
                sent = self.link.session.borrow_mut().filtered_with(picture, rgba);
            }
        };
        if self.engine.takes(&event) {
            self.engine.call(event, &mut answer)?;
        } else if let Event::Filter { rgba, .. } = event {
            answer(Answer::Pixels(&rgba));
        }
        self.sent(sent, || {
            format!("filter: rgba must keep the {width} x {height} pixels it was given")
        })
    }

    fn sound(&self, wanted: SoundWanted) -> Result<(), Fault> {
        let ms = wanted.ms;
        let (mut wanted, mut sent) = (Some(wanted), Ok(()));
        let mut given = (0, 0, 0);
        let mut answer = |answer: Answer<'_>| {
            let Some(wanted) = wanted.take() else { return };
            let mut session = self.link.session.borrow_mut();
            sent = if let Answer::Sound {
                sample_rate,
                channels,
                samples,
            } = answer
            {
                given = (sample_rate, channels, samples.len());
                session.sound(wanted, sample_rate, channels, samples)
            } else {
                session.sound(wanted, SILENCE.0, SILENCE.1, &[])
            };
        };
        let event = Event::Sound { ms };
        if self.engine.takes(&event) {
            self.engine.call(event, &mut answer)?;
        } else {
            answer(Answer::Nothing);
        }
        let (rate, channels, count) = given;
        self.sent(sent, || {
            format!("sound: {count} samples are not {ms} ms at {rate} Hz with {channels} channels")
        })
    }
}

/// `text` as Open Record draws it: at most [`MAX_WIDGET_CHARS`] characters,
/// a space for each control character but the line feed.
fn shown_text(text: &str) -> String {
    let kept = text.chars().filter(|&c| c != '\r');
    kept.map(|c| if c.is_control() && c != '\n' { ' ' } else { c })
        .take(MAX_WIDGET_CHARS)
        .collect()
}
