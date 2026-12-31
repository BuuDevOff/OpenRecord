use std::sync::atomic::AtomicUsize;
use std::time::Duration;

use openrecord_domain::plugin::effect::{EffectControl, EffectPass, EffectSetting};
use openrecord_domain::plugin::settings::LocalText;

use super::*;

const PATIENCE: Duration = Duration::from_secs(20);

fn id(text: &str) -> PluginId {
    PluginId::parse(text).unwrap()
}

fn blur() -> PluginId {
    id("org.example.blur")
}

/// An effect of one pass and one number, whose shader is `shader`.
fn source(shader: &str, moves: bool) -> EffectSource {
    let label = LocalText::new([("en".into(), "Strength".into())].into()).unwrap();
    EffectSource {
        description: EffectDescription {
            shaders: 1,
            passes: vec![EffectPass {
                shader: 0,
                shrink: 1,
            }],
            settings: vec![EffectSetting {
                key: "strength".into(),
                label,
                control: EffectControl::Number {
                    min: 0.0,
                    max: 100.0,
                    step: 1.0,
                    default: 20.0,
                },
                only_when: None,
            }],
            moves,
            ..EffectDescription::default()
        },
        shaders: vec![shader.into()],
    }
}

fn installed(on: Option<EffectSource>) -> InstalledEffect {
    InstalledEffect {
        plugin: blur(),
        name: "Blur".into(),
        on,
    }
}

/// Plugins a test changes.
#[derive(Debug, Default)]
struct Plugins(Mutex<Vec<InstalledEffect>>);

impl CardEffectPlugins for Plugins {
    fn card_effects(&self) -> Vec<InstalledEffect> {
        lock(&self.0).clone()
    }
}

/// Counts what it compiles; "bad" does not run, and "slow" waits for the
/// test.
#[derive(Debug)]
struct Compiler {
    compiled: AtomicUsize,
    go_on: Mutex<std::sync::mpsc::Receiver<()>>,
}

impl EffectCompiler for Compiler {
    fn compile(&self, shader: &str) -> Result<Arc<[u8]>, String> {
        self.compiled.fetch_add(1, Ordering::SeqCst);
        if shader == "slow" {
            let _ = lock(&self.go_on).recv_timeout(PATIENCE);
        }
        if shader == "bad" {
            return Err("line 1: nothing".into());
        }
        Ok(shader.as_bytes().into())
    }
}

struct Rig {
    plugins: Arc<Plugins>,
    compiler: Arc<Compiler>,
    go_on: std::sync::mpsc::Sender<()>,
    effects: CardEffects,
}

impl Rig {
    fn new() -> Self {
        let (go_on, wait) = std::sync::mpsc::channel();
        let plugins = Arc::new(Plugins::default());
        let compiler = Arc::new(Compiler {
            compiled: AtomicUsize::new(0),
            go_on: Mutex::new(wait),
        });
        let made: Arc<dyn EffectCompiler> = compiler.clone();
        Self {
            effects: CardEffects::new(plugins.clone(), Some(made)),
            plugins,
            compiler,
            go_on,
        }
    }

    fn have(&self, on: Option<EffectSource>) {
        *lock(&self.plugins.0) = vec![installed(on)];
        self.effects.refresh();
    }

    fn standing(&self) -> Option<EffectStanding> {
        let offered = self.effects.offered();
        offered.first().map(|effect| effect.standing.clone())
    }

    fn wait_for(&self, wanted: Option<&EffectStanding>) {
        let deadline = Instant::now() + PATIENCE;
        while self.standing().as_ref() != wanted {
            assert!(Instant::now() < deadline, "{:?}", self.standing());
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// What an item with this strength draws.
    fn run(&self, strength: &str) -> Option<EffectRun> {
        let settings = [("strength".to_owned(), strength.to_owned())].into();
        let filter = PluginFilter {
            plugin: blur(),
            settings,
        };
        match self.effects.now().layer(&filter)? {
            LayerFilter::Effect(run) => Some(*run),
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn an_effect_is_left_out_until_it_is_ready_and_once_it_is_off_or_gone() {
    let rig = Rig::new();
    rig.have(None);
    rig.wait_for(Some(&EffectStanding::Off));
    assert!(rig.effects.now().has(&blur()));
    assert_eq!(rig.run("1"), None);

    let mut changes = rig.effects.changes();
    let before = rig.effects.generation();
    rig.have(Some(source("slow", false)));
    rig.wait_for(Some(&EffectStanding::Preparing));
    assert_eq!(rig.run("1"), None);
    rig.go_on.send(()).unwrap();
    rig.wait_for(Some(&EffectStanding::Ready));
    assert!(rig.effects.generation() > before);
    let mut context = Context::from_waker(std::task::Waker::noop());
    let told = Pin::new(&mut changes).poll_next(&mut context);
    assert_eq!(told, Poll::Ready(Some(())));
    assert!(rig.run("1").is_some());

    // Asked again without a change, it keeps its program: what draws keeps
    // its shaders by it, and a still scene is not composed again.
    let (one, compiled) = (rig.run("1").unwrap(), &rig.compiler.compiled);
    rig.effects.refresh();
    let deadline = Instant::now() + PATIENCE;
    while lock(&rig.effects.shared.work).working {
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    assert_eq!(rig.run("1").unwrap(), one);
    assert_eq!(compiled.load(Ordering::SeqCst), 1);

    rig.have(None);
    rig.wait_for(Some(&EffectStanding::Off));
    assert_eq!(rig.run("1"), None);
    lock(&rig.plugins.0).clear();
    rig.effects.refresh();
    rig.wait_for(None);
    assert!(!rig.effects.now().has(&blur()));
}

#[test]
fn a_shader_that_does_not_run_says_why() {
    let rig = Rig::new();
    rig.have(Some(source("bad", false)));
    rig.wait_for(Some(&EffectStanding::Failed("line 1: nothing".into())));
    assert_eq!(rig.run("1"), None);
    // A new version of the plugin takes its place.
    rig.have(Some(source("good", false)));
    rig.wait_for(Some(&EffectStanding::Ready));
}

#[test]
fn each_item_has_its_values_and_time_passes_only_for_what_moves() {
    let rig = Rig::new();
    rig.have(Some(source("still", false)));
    rig.wait_for(Some(&EffectStanding::Ready));
    let first = |run: &EffectRun| run.params[0][0].to_bits();
    let (soft, strong) = (rig.run("10").unwrap(), rig.run("90").unwrap());
    assert_eq!(first(&soft), 10.0_f32.to_bits());
    assert_eq!(first(&strong), 90.0_f32.to_bits());
    std::thread::sleep(Duration::from_millis(3));
    assert_eq!(rig.run("10").unwrap(), soft, "the same picture");

    rig.have(Some(source("moving", true)));
    let deadline = Instant::now() + PATIENCE;
    while rig.run("10").is_none_or(|run| !run.program.moves) {
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    let before = rig.run("10").unwrap();
    std::thread::sleep(Duration::from_millis(3));
    let after = rig.run("10").unwrap();
    assert!(after.time > before.time);
    // One moment for a whole picture.
    let now = rig.effects.now();
    let filter = PluginFilter::new(blur());
    let one = now.layer(&filter);
    std::thread::sleep(Duration::from_millis(3));
    assert_eq!(now.layer(&filter), one);
}

#[test]
fn without_a_compiler_nothing_is_drawn_and_the_interface_can_say_so() {
    let plugins = Arc::new(Plugins::default());
    lock(&plugins.0).push(installed(Some(source("good", false))));
    let effects = CardEffects::new(plugins, None);
    effects.refresh();
    let deadline = Instant::now() + PATIENCE;
    while effects.offered().is_empty() {
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    assert_eq!(effects.offered()[0].standing, EffectStanding::NotHere);
    assert!(effects.now().layer(&PluginFilter::new(blur())).is_none());
}
