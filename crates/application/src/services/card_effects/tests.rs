use std::sync::atomic::AtomicUsize;
use std::time::Duration;

use openrecord_domain::plugin::effect::{
    EffectAction, EffectControl, EffectHides, EffectMoves, EffectPass, EffectSetting,
};
use openrecord_domain::plugin::settings::LocalText;
use openrecord_domain::scene::{LayerEffects, SourceFilter};

use super::*;
use crate::ports::compositor::{EffectRun, LayerFilter};
use crate::services::plugin_actions::ActionId;

const PATIENCE: Duration = Duration::from_secs(20);

fn id(text: &str) -> PluginId {
    PluginId::parse(text).unwrap()
}

fn blur() -> PluginId {
    id("org.example.blur")
}

fn text(english: &str) -> LocalText {
    LocalText::new([("en".into(), english.into())].into()).unwrap()
}

/// An effect of one pass and one number, whose shader is `shader`.
fn source(shader: &str, moves: bool) -> EffectSource {
    EffectSource {
        description: EffectDescription {
            shaders: 1,
            passes: vec![EffectPass {
                shader: 0,
                shrink: 1,
                only_when: None,
            }],
            settings: vec![EffectSetting {
                key: "strength".into(),
                label: text("Strength"),
                control: EffectControl::Number {
                    min: 0.0,
                    max: 100.0,
                    step: 1.0,
                    default: 20.0,
                },
                only_when: None,
            }],
            moves: if moves {
                EffectMoves::Always
            } else {
                EffectMoves::Never
            },
            ..EffectDescription::default()
        },
        shaders: vec![shader.into()],
    }
}

fn installed(on: Option<EffectSource>) -> InstalledEffect {
    InstalledEffect {
        plugin: blur(),
        name: "Blur".into(),
        described: on.as_ref().map(|on| on.description.clone()),
        on,
    }
}

/// Plugins a test changes.
#[derive(Debug, Default)]
struct Plugins {
    installed: Mutex<Vec<InstalledEffect>>,
    /// The files of the user, by path.
    files: Mutex<BTreeMap<String, String>>,
}

impl CardEffectPlugins for Plugins {
    fn card_effects(&self) -> Vec<InstalledEffect> {
        lock(&self.installed).clone()
    }

    fn stamp(&self, file: &str) -> Option<FileStamp> {
        let bytes = lock(&self.files).get(file)?.len() as u64;
        Some(FileStamp {
            bytes,
            written: None,
        })
    }

    fn shader(&self, file: &str) -> Option<Arc<str>> {
        lock(&self.files).get(file).map(|text| text.as_str().into())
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
    view: Mutex<EffectsView>,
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
        let effects = CardEffects::new(plugins.clone(), Some(made));
        Self {
            view: Mutex::new(effects.view()),
            effects,
            plugins,
            compiler,
            go_on,
        }
    }

    fn have(&self, on: Option<EffectSource>) {
        *lock(&self.plugins.installed) = vec![installed(on)];
        self.effects.refresh();
    }

    fn standing(&self) -> Option<EffectStanding> {
        self.effects.standing(&item(7), &SettingValues::new())
    }

    fn wait_for(&self, wanted: Option<&EffectStanding>) {
        let deadline = Instant::now() + PATIENCE;
        while self.standing().as_ref() != wanted {
            assert!(Instant::now() < deadline, "{:?}", self.standing());
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// What item 7 with this strength draws.
    fn run(&self, strength: &str) -> Option<EffectRun> {
        run_in(&mut lock(&self.view), 7, "strength", strength)
    }
}

fn item(number: u64) -> ItemEffect {
    ItemEffect {
        opened: 0,
        item: SceneItemId::from_raw(number),
        plugin: blur(),
        place: 0,
    }
}

fn with(key: &str, value: &str) -> LayerEffects {
    let settings = [(key.to_owned(), value.to_owned())].into();
    LayerEffects {
        filters: vec![SourceFilter::Plugin(PluginFilter {
            settings,
            ..PluginFilter::new(blur())
        })],
        ..LayerEffects::default()
    }
}

fn first(mut chain: Vec<LayerFilter>) -> Option<EffectRun> {
    match chain.pop()? {
        LayerFilter::Effect(run) => Some(*run),
        other => panic!("{other:?}"),
    }
}

/// What `item` with `value` under `key` draws in the next picture of `view`.
fn run_in(view: &mut EffectsView, item: u64, key: &str, value: &str) -> Option<EffectRun> {
    let effects = with(key, value);
    let now = view.begin(std::iter::once(&effects));
    let path = [SceneItemId::from_raw(item)];
    now.chain(&path, &effects, &|_| None).and_then(first)
}

#[test]
fn an_effect_is_left_out_until_it_is_ready_and_once_it_is_off_or_gone() {
    let rig = Rig::new();
    rig.have(None);
    rig.wait_for(Some(&EffectStanding::Off));
    let programs = |rig: &Rig| {
        let effects = with("strength", "1");
        let now = lock(&rig.view).begin(std::iter::once(&effects));
        let count = now.programs(&effects).count();
        count
    };
    assert_eq!(programs(&rig), 0, "an effect, though off");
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
    lock(&rig.plugins.installed).clear();
    rig.effects.refresh();
    rig.wait_for(None);
    assert_eq!(programs(&rig), 1, "unknown: it may be a program");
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
    let number = |run: &EffectRun| run.params[0][0].to_bits();
    let (soft, strong) = (rig.run("10").unwrap(), rig.run("90").unwrap());
    assert_eq!(number(&soft), 10.0_f32.to_bits());
    assert_eq!(number(&strong), 90.0_f32.to_bits());
    std::thread::sleep(Duration::from_millis(3));
    assert_eq!(rig.run("10").unwrap(), soft, "the same picture");

    rig.have(Some(source("moving", true)));
    let deadline = Instant::now() + PATIENCE;
    while rig.run("10").is_none_or(|run| !run.moves) {
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    let before = rig.run("10").unwrap();
    std::thread::sleep(Duration::from_millis(3));
    let after = rig.run("10").unwrap();
    assert!(after.time > before.time);
    // One moment for a whole picture.
    let effects = with("strength", "10");
    let now = lock(&rig.view).begin(std::iter::once(&effects));
    let path = [SceneItemId::from_raw(7)];
    let one = now.chain(&path, &effects, &|_| None).and_then(first);
    std::thread::sleep(Duration::from_millis(3));
    assert_eq!(now.chain(&path, &effects, &|_| None).and_then(first), one);
}

/// `source` that reads its own past.
fn remembering() -> EffectSource {
    let mut source = source("past", false);
    source.description.remembers = Some(0);
    source
}

#[test]
fn each_item_of_each_view_has_its_own_past() {
    let rig = Rig::new();
    rig.have(Some(remembering()));
    rig.wait_for(Some(&EffectStanding::Ready));
    let past = |view: &mut EffectsView, item| run_in(view, item, "strength", "1").unwrap().memory;
    let (mut one, mut other) = (rig.effects.view(), rig.effects.view());
    let (a, b) = (past(&mut one, 7).unwrap(), past(&mut one, 8).unwrap());
    assert_ne!(a.owner, b.owner);
    assert_ne!(a.moment, b.moment, "another picture");
    assert_eq!(past(&mut one, 7).unwrap().owner, a.owner);
    assert_ne!(past(&mut other, 7).unwrap().owner, a.owner);
    one.follow_collection(3);
    assert_ne!(past(&mut one, 7).unwrap().owner, a.owner);
}

#[test]
fn an_action_is_offered_while_the_effect_is_on_and_reaches_its_shader() {
    let rig = Rig::new();
    let actions = Arc::new(PluginActions::default());
    rig.effects.offer_actions(Arc::clone(&actions));
    let mut hold = source("hold", false);
    hold.description.actions = vec![EffectAction {
        id: "hold".into(),
        label: text("Hold"),
    }];
    rig.have(Some(hold));
    rig.wait_for(Some(&EffectStanding::Ready));
    let id = ActionId::new(blur(), "hold").unwrap();
    assert_eq!(actions.of(&blur())[0].plugin_name, "Blur");
    let given = |rig: &Rig| rig.run("1").unwrap().actions[0];
    let same = |given: [f32; 4], on: f32, presses: f32| {
        assert_eq!(
            [given[0], given[2]].map(f32::to_bits),
            [on, presses].map(f32::to_bits)
        );
    };
    same(given(&rig), 0.0, 0.0);
    let before = rig.effects.generation();
    assert!(actions.press(&id));
    assert!(rig.effects.generation() > before, "the views draw again");
    same(given(&rig), 1.0, 1.0);
    assert!(given(&rig)[1] < 20.0);
    assert!(actions.press(&id));
    same(given(&rig), 0.0, 2.0);

    rig.have(None);
    rig.wait_for(Some(&EffectStanding::Off));
    // They go with the last holder of what was offered: the thread that
    // read the plugins again lets go of it just after the effect is off.
    let deadline = Instant::now() + PATIENCE;
    while !actions.all().is_empty() {
        assert!(Instant::now() < deadline, "{:?}", actions.all());
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_file_of_the_user_is_compiled_while_a_view_runs_it_and_again_when_it_changes() {
    let rig = Rig::new();
    let mut own = source("", false);
    own.description.user_shaders = [(0, "code".to_owned())].into();
    own.description.settings[0] = EffectSetting {
        key: "code".into(),
        label: text("Code"),
        control: EffectControl::Shader,
        only_when: None,
    };
    rig.have(Some(own));
    rig.wait_for(Some(&EffectStanding::NoFile));
    let write = |text: &str| lock(&rig.plugins.files).insert("a.wgsl".into(), text.into());
    let settings: SettingValues = [("code".to_owned(), "a.wgsl".to_owned())].into();
    let draw = || run_in(&mut lock(&rig.view), 7, "code", "a.wgsl");
    let reaches = |wanted: EffectStanding| {
        let deadline = Instant::now() + PATIENCE;
        while rig.effects.standing(&item(7), &settings).as_ref() != Some(&wanted) {
            assert!(Instant::now() < deadline, "never {wanted:?}");
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    assert_eq!(draw(), None);
    reaches(EffectStanding::FileUnreadable);
    write("good");
    reaches(EffectStanding::Ready);
    assert_eq!(*draw().unwrap().program.code[0], *b"good");
    write("bad");
    reaches(EffectStanding::Failed("line 1: nothing".into()));
    assert_eq!(draw(), None);
    write("better");
    reaches(EffectStanding::Ready);

    // No view runs it any more: it is forgotten, and the thread ends.
    assert_eq!(run_in(&mut lock(&rig.view), 7, "code", ""), None);
    let deadline = Instant::now() + PATIENCE;
    while lock(&rig.effects.shared.work).working {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(rig.effects.shared.state().users.len(), 0);
}

#[test]
fn a_file_is_asked_for_only_by_a_pass_that_is_not_left_out() {
    let rig = Rig::new();
    let mut looks = source("", false);
    let own = EffectPass {
        shader: 0,
        shrink: 1,
        only_when: Some(("own".into(), "true".into())),
    };
    let last = EffectPass {
        shader: 1,
        shrink: 1,
        only_when: None,
    };
    let setting = |key: &str, control| EffectSetting {
        key: key.into(),
        label: text(key),
        control,
        only_when: None,
    };
    looks.description.shaders = 2;
    looks.description.passes = vec![own, last];
    looks.description.settings = vec![
        setting("own", EffectControl::Toggle { default: false }),
        setting("code", EffectControl::Shader),
    ];
    looks.description.user_shaders = [(0, "code".to_owned())].into();
    looks.shaders = vec!["".into(), "looks".into()];
    assert_eq!(looks.description.validate(), Ok(()));
    lock(&rig.plugins.files).insert("bad.wgsl".into(), "bad".into());
    rig.have(Some(looks));

    // Left out, with no file chosen: ready, and drawn without it.
    rig.wait_for(Some(&EffectStanding::Ready));
    let values = |own: &str, code: &str| -> SettingValues {
        [("own", own), ("code", code)]
            .map(|(key, value)| (key.to_owned(), value.to_owned()))
            .into()
    };
    let standing = |values: &SettingValues| rig.effects.standing(&item(7), values).unwrap();
    let draw = |values: &SettingValues| {
        let layer = LayerEffects {
            filters: vec![SourceFilter::Plugin(PluginFilter {
                settings: values.clone(),
                ..PluginFilter::new(blur())
            })],
            ..LayerEffects::default()
        };
        let now = lock(&rig.view).begin(std::iter::once(&layer));
        now.chain(&[SceneItemId::from_raw(7)], &layer, &|_| None)
            .and_then(first)
    };
    let run = draw(&values("false", "")).expect("drawn");
    assert_eq!(run.left_out, 1);
    let code: Vec<&[u8]> = run.program.code.iter().map(|code| &**code).collect();
    assert_eq!(code, [&b""[..], b"looks"]);

    // Wanted, it is asked for, and one that does not run says why.
    assert_eq!(standing(&values("true", "")), EffectStanding::NoFile);
    assert!(draw(&values("true", "")).is_none());
    let broken = values("true", "bad.wgsl");
    let deadline = Instant::now() + PATIENCE;
    while standing(&broken) != EffectStanding::Failed("line 1: nothing".into()) {
        assert!(draw(&broken).is_none());
        assert!(Instant::now() < deadline, "{:?}", standing(&broken));
        std::thread::sleep(Duration::from_millis(2));
    }
    // The broken file does not stop a look that does not run it.
    let other = values("false", "bad.wgsl");
    assert_eq!(standing(&other), EffectStanding::Ready);
    assert!(draw(&other).is_some());
}

#[test]
fn an_effect_too_slow_is_off_on_its_item_until_its_values_change_or_it_is_tried_again() {
    let rig = Rig::new();
    rig.have(Some(source("slow card", false)));
    rig.wait_for(Some(&EffectStanding::Ready));
    let settings: SettingValues = [("strength".to_owned(), "9".to_owned())].into();
    let stop = || rig.effects.shared.stop(item(7), settings.clone());
    // The view tells it by the times of the card.
    let slow = rig.run("9").unwrap();
    for _ in 0..8 {
        slow.cost.record(Duration::from_millis(12));
    }
    let deadline = Instant::now() + PATIENCE;
    while rig.run("9").is_some() {
        assert!(Instant::now() < deadline, "never turned off");
        std::thread::sleep(Duration::from_millis(20));
    }
    let standing = |values: &SettingValues| rig.effects.standing(&item(7), values).unwrap();
    assert_eq!(standing(&settings), EffectStanding::TooSlow);
    assert!(rig.run("3").is_some(), "other values, another try");
    let mut view = rig.effects.view();
    assert!(
        run_in(&mut view, 8, "strength", "9").is_some(),
        "another item"
    );
    assert!(
        run_in(&mut view, 7, "strength", "9").is_none(),
        "in every view"
    );
    rig.effects.try_again(&item(7));
    assert_eq!(standing(&settings), EffectStanding::Ready);
    assert!(rig.run("9").is_some());
    stop();
    rig.have(None);
    rig.wait_for(Some(&EffectStanding::Off));
    rig.have(Some(source("slow card", false)));
    rig.wait_for(Some(&EffectStanding::Ready));
    assert!(rig.run("9").is_some(), "turned on again");
}

#[test]
fn without_a_compiler_nothing_is_drawn_and_the_interface_can_say_so() {
    let plugins = Arc::new(Plugins::default());
    lock(&plugins.installed).push(installed(Some(source("good", false))));
    let effects = CardEffects::new(plugins, None);
    effects.refresh();
    let deadline = Instant::now() + PATIENCE;
    while effects.offered().is_empty() {
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    let standing = effects.standing(&item(7), &SettingValues::new());
    assert_eq!(standing, Some(EffectStanding::NotHere));
    assert!(run_in(&mut effects.view(), 7, "strength", "1").is_none());
}

/// The effect of `source`, which hides its source.
fn hiding(shader: &str) -> EffectSource {
    let mut source = source(shader, false);
    source.description.hides = EffectHides::Always;
    source
}

/// Whether a view draws the layer of item 7 with `filter`.
fn shown(rig: &Rig, filter: &PluginFilter) -> bool {
    let layer = LayerEffects {
        filters: vec![SourceFilter::Plugin(filter.clone())],
        ..LayerEffects::default()
    };
    let now = lock(&rig.view).begin(std::iter::once(&layer));
    let path = [SceneItemId::from_raw(7)];
    now.chain(&path, &layer, &|_| None).is_some()
}

#[test]
fn a_source_that_is_hidden_shows_only_with_its_effect() {
    let rig = Rig::new();
    let filter = PluginFilter::new(blur());
    // Not compiled yet, then ready.
    rig.have(Some(hiding("slow")));
    rig.wait_for(Some(&EffectStanding::Preparing));
    assert!(!shown(&rig, &filter));
    rig.go_on.send(()).unwrap();
    rig.wait_for(Some(&EffectStanding::Ready));
    assert!(shown(&rig, &filter));
    // Too slow, then tried again.
    rig.effects.shared.stop(item(7), SettingValues::new());
    rig.wait_for(Some(&EffectStanding::TooSlow));
    assert!(!shown(&rig, &filter));
    rig.effects.try_again(&item(7));
    assert!(shown(&rig, &filter));
    // A shader that does not run.
    rig.have(Some(hiding("bad")));
    rig.wait_for(Some(&EffectStanding::Failed("line 1: nothing".into())));
    assert!(!shown(&rig, &filter));
    let compiled = rig.compiler.compiled.load(Ordering::SeqCst);
    rig.effects.try_again(&item(7));
    let deadline = Instant::now() + PATIENCE;
    while rig.compiler.compiled.load(Ordering::SeqCst) == compiled {
        assert!(Instant::now() < deadline, "never compiled again");
        std::thread::yield_now();
    }
    // Off: its package still says that it hides.
    let mut off = installed(None);
    off.described = Some(hiding("bad").description);
    *lock(&rig.plugins.installed) = vec![off];
    rig.effects.refresh();
    rig.wait_for(Some(&EffectStanding::Off));
    assert!(!shown(&rig, &filter));
    // Gone: the filter of the item remembers it, or nothing does.
    lock(&rig.plugins.installed).clear();
    rig.effects.refresh();
    rig.wait_for(None);
    let remembers = PluginFilter {
        hides: true,
        ..filter.clone()
    };
    assert!(!shown(&rig, &remembers));
    assert!(shown(&rig, &filter));
}

#[test]
fn a_toggle_of_the_user_says_whether_the_source_is_hidden() {
    let rig = Rig::new();
    let mut by = source("bad", false);
    by.description.settings[0] = EffectSetting {
        key: "hide".into(),
        label: text("Hide"),
        control: EffectControl::Toggle { default: true },
        only_when: None,
    };
    by.description.hides = EffectHides::Setting("hide".into());
    rig.have(Some(by));
    rig.wait_for(Some(&EffectStanding::Failed("line 1: nothing".into())));
    let with = |hide: &str| PluginFilter {
        settings: [("hide".to_owned(), hide.to_owned())].into(),
        // What it says now wins over what it said.
        hides: hide == "false",
        ..PluginFilter::new(blur())
    };
    assert!(!shown(&rig, &with("true")));
    assert!(shown(&rig, &with("false")));
}

#[test]
fn a_hidden_source_waits_for_the_picture_of_its_effect() {
    let rig = Rig::new();
    let mut masked = hiding("mask");
    masked.description.settings[0] = EffectSetting {
        key: "mask".into(),
        label: text("Mask"),
        control: EffectControl::Picture,
        only_when: None,
    };
    rig.have(Some(masked));
    rig.wait_for(Some(&EffectStanding::Ready));
    let layer = with("mask", "a.png");
    let settings: SettingValues = [("mask".to_owned(), "a.png".to_owned())].into();
    let path = [SceneItemId::from_raw(7)];
    let mut view = rig.effects.view();
    let now = view.begin(std::iter::once(&layer));
    assert!(now.chain(&path, &layer, &|_| None).is_none());
    view.ran(false);
    let standing = || rig.effects.standing(&item(7), &settings).unwrap();
    assert_eq!(standing(), EffectStanding::NotDrawn);
    let now = view.begin(std::iter::once(&layer));
    let drawn = now.chain(&path, &layer, &|_| Some(3)).and_then(first);
    assert_eq!(drawn.unwrap().picture, Some(3));
    view.ran(false);
    assert_eq!(standing(), EffectStanding::Ready);
    // The filters failed, until the view is gone.
    view.ran(true);
    assert_eq!(standing(), EffectStanding::NotDrawn);
    drop(view);
    assert_eq!(standing(), EffectStanding::Ready);
}

#[test]
fn a_system_without_effects_shows_no_hidden_source() {
    let plugins = Arc::new(Plugins::default());
    lock(&plugins.installed).push(installed(Some(hiding("good"))));
    let effects = CardEffects::new(plugins, None);
    effects.refresh();
    let deadline = Instant::now() + PATIENCE;
    while effects.offered().is_empty() {
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    let layer = with("strength", "1");
    let mut view = effects.view();
    let now = view.begin(std::iter::once(&layer));
    let path = [SceneItemId::from_raw(7)];
    assert!(now.chain(&path, &layer, &|_| None).is_none());
}
