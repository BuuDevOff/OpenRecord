//! What the command line asks for.

use std::ffi::OsString;
use std::path::PathBuf;

use openrecord_plugins::manifest::Target;

/// What to do.
#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    /// Print this and nothing else.
    Say(String),
    /// Something with the plugins.
    Plugin(PluginCommand),
}

/// What to do with the Marketplace's list, or with a plugin being written.
#[derive(Debug, PartialEq, Eq)]
pub enum PluginCommand {
    /// Add the plugin of a link, a folder or a file.
    Add(OsString),
    /// Take one out.
    Delete(OsString),
    /// Show them.
    List,
    /// Start a plugin from a template.
    New(NewPlugin),
    /// Make the secret key a publisher signs with.
    Key(PathBuf),
    /// Say whether Open Record would accept a plugin being written.
    Check(Project),
    /// Make the signed file of a plugin.
    Pack {
        /// The plugin.
        project: Project,
        /// The file of the secret key.
        key: PathBuf,
        /// The file to write, when not the usual one.
        out: Option<PathBuf>,
    },
}

/// A plugin to start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewPlugin {
    /// Its folder.
    pub folder: PathBuf,
    /// What it is written in.
    pub language: String,
    /// What it does.
    pub kind: String,
    /// Its identifier, when not made from the folder's name.
    pub id: Option<String>,
    /// Its title, when not made from the folder's name.
    pub name: Option<String>,
    /// Who makes it.
    pub publisher: Option<String>,
}

/// The folder of a plugin being written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    /// The one with its `plugin.json`.
    pub folder: PathBuf,
    /// Its programs, each for a system or for this one. None: where the
    /// build puts it.
    pub programs: Vec<(Option<Target>, PathBuf)>,
}

const HELP: &str = "\
Open Record from the command line.

Usage: or <command>

Commands:
  plugin       Manage the plugins you add to the Marketplace, or make one

Options:
  -h, --help     Show this help
  -V, --version  Show the version

Run `or <command> --help` for more about a command.";

const PLUGIN_HELP: &str = "\
Manage the plugins you add to the Marketplace of Open Record, or make one.

Usage: or plugin <command>

Plugins you add:
  add <source>     Add a plugin to the Marketplace
  delete <plugin>  Remove a plugin you added
  list             List the plugins you added

Plugins you make:
  new <folder>     Start a plugin from a template
  key <file>       Make the secret key you sign your plugins with
  check [folder]   Check that Open Record would accept your plugin
  pack [folder]    Make the .orplugin file your users install

<source> is one of:
  a GitHub link    https://github.com/owner/name, a release or its file
  a path           a plugin folder or an .orplugin file

<plugin> is its title, its identifier, its link or its path.

Examples:
  or plugin add https://github.com/owner/name
  or plugin add ./my-plugin
  or plugin delete \"My plugin\"

Adding a plugin does not install it. Open Record shows its permissions and
asks you first.

Run `or plugin <command> --help` for the options of `new`, `check` and `pack`.";

const NEW_HELP: &str = "\
Start a plugin from a template. Works offline.

Usage: or plugin new <folder> --language <language> [options]

Options:
  --language <language>  js, ts, lua, go or rust. Leave it out for an effect
  --kind <kind>          widget (a text, the default), source (a picture,
                         not in go), audio-effect, video-filter,
                         destination (rust only), or effect: shaders that
                         Open Record runs on the graphics card, in WGSL
  --id <identifier>      Such as org.example.my-plugin
  --name <title>         The title your users see
  --publisher <name>     Who makes it

What you leave out is made from the folder's name. All of it is in
plugin.json: change it there later. A folder that has files in it is left
as it is.

Examples:
  or plugin new my-widget --language ts --name \"My widget\"
  or plugin new my-effect --kind effect";

const KEY_HELP: &str = "\
Make the secret key you sign your plugins with.

Usage: or plugin key <file>

You need one key for all your plugins. Whoever has the file can sign plugins
as you: keep it out of your repository, and keep a copy. It is never written
over another file, and never shown. The public key is shown: your users can
add it to the publishers they trust.";

const PACK_HELP: &str = "\
Check your plugin, or make the .orplugin file your users install.

Usage: or plugin check [folder] [--program <file>]
       or plugin pack [folder] --key <file> [options]

[folder] is the one with plugin.json, the current one when left out.

Options:
  --key <file>      The secret key made by `or plugin key`
  --out <file>      The file to make, <identifier>-<version>.orplugin in the
                    plugin's folder when left out
  --program <file>  The built program of a plugin written in Go, Rust or
                    another compiled language. Left out, the one your build
                    made for this system is taken. For several systems, give
                    each: --program windows-x86_64=<file>

A script needs no build: TypeScript is turned into JavaScript here. Its types
are not checked: use your editor or tsc.

An effect is made of effect.json and the shaders it names. They are read and
checked as Open Record does, and a mistake is said with its file and line.";

fn is_help(word: &str) -> bool {
    matches!(word, "-h" | "--help" | "help")
}

fn wrong(what: &str, help: &str) -> String {
    format!("Error: {what}\nRun `{help} --help` to see what it accepts.")
}

/// Read the arguments after the program's name.
///
/// # Errors
///
/// What is wrong with them, to be printed.
pub fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Command, String> {
    let mut arguments = arguments.into_iter();
    let Some(first) = arguments.next() else {
        return Ok(Command::Say(HELP.to_owned()));
    };
    match first.to_string_lossy().as_ref() {
        word if is_help(word) => Ok(Command::Say(HELP.to_owned())),
        "-V" | "--version" => Ok(Command::Say(format!(
            "or {} (Open Record)",
            env!("CARGO_PKG_VERSION")
        ))),
        "plugin" => plugin(arguments.collect()),
        word => Err(wrong(&format!("unknown command `{word}`."), "or")),
    }
}

fn plugin(arguments: Vec<OsString>) -> Result<Command, String> {
    let help = || Ok(Command::Say(PLUGIN_HELP.to_owned()));
    let mut arguments = arguments.into_iter();
    let Some(first) = arguments.next() else {
        return help();
    };
    let first = first.to_string_lossy().into_owned();
    let rest: Vec<OsString> = arguments.collect();
    if rest.iter().any(|word| word == "-h" || word == "--help") {
        return Ok(Command::Say(
            match first.as_str() {
                "new" => NEW_HELP,
                "key" => KEY_HELP,
                "check" | "pack" => PACK_HELP,
                _ => PLUGIN_HELP,
            }
            .to_owned(),
        ));
    }
    let one = |missing: &str| match rest.as_slice() {
        [] => Err(wrong(missing, "or plugin")),
        [word] => Ok(word.clone()),
        // A path or a title typed without its quotes.
        [_, ..] => Err(wrong(TOO_MANY, "or plugin")),
    };
    Ok(Command::Plugin(match first.as_str() {
        word if is_help(word) => return help(),
        "add" => PluginCommand::Add(one("which plugin? Give a GitHub link or a path.")?),
        "delete" | "remove" => {
            PluginCommand::Delete(one("which plugin? Give its title, link or path.")?)
        }
        "list" if rest.is_empty() => PluginCommand::List,
        "list" => return Err(wrong("`list` takes nothing after it.", "or plugin")),
        "key" => PluginCommand::Key(one("which file? Name the one to write.")?.into()),
        "new" => new(rest).map_err(|what| wrong(&what, "or plugin new"))?,
        "check" => check(rest).map_err(|what| wrong(&what, "or plugin check"))?,
        "pack" => pack(rest).map_err(|what| wrong(&what, "or plugin pack"))?,
        word => {
            return Err(wrong(
                &format!("unknown command `plugin {word}`."),
                "or plugin",
            ))
        }
    }))
}

const TOO_MANY: &str = "too many words. Put a title or a path that has spaces in quotes.";

/// The options `known` and the one other word of a command, as typed.
struct Words {
    known: &'static [&'static str],
    options: Vec<(&'static str, OsString)>,
    word: Option<OsString>,
}

impl Words {
    /// `--name value` or `--name=value`, in any order.
    fn read(words: Vec<OsString>, known: &'static [&'static str]) -> Result<Self, String> {
        let mut read = Self {
            known,
            options: Vec::new(),
            word: None,
        };
        let mut words = words.into_iter();
        while let Some(word) = words.next() {
            let text = word.to_str().filter(|text| text.starts_with('-'));
            let Some(text) = text else {
                if read.word.replace(word).is_some() {
                    return Err(TOO_MANY.to_owned());
                }
                continue;
            };
            let (name, value) = match text.split_once('=') {
                Some((name, value)) => (name, Some(OsString::from(value))),
                None => (text, None),
            };
            let Some(&name) = read.known.iter().find(|known| **known == name) else {
                return Err(format!("unknown option `{name}`."));
            };
            let value = value
                .or_else(|| words.next())
                .filter(|value| !value.is_empty())
                .ok_or_else(|| format!("`{name}` needs a value after it."))?;
            read.options.push((name, value));
        }
        Ok(read)
    }

    /// The value of `name`, given once at most.
    fn one(&mut self, name: &str) -> Result<Option<OsString>, String> {
        let mut all = self.all(name);
        let value = all.pop();
        if all.is_empty() {
            Ok(value)
        } else {
            Err(format!("`{name}` is given twice."))
        }
    }

    fn all(&mut self, name: &str) -> Vec<OsString> {
        self.options
            .extract_if(.., |(option, _)| *option == name)
            .map(|(_, value)| value)
            .collect()
    }

    fn text(&mut self, name: &str) -> Result<Option<String>, String> {
        self.one(name)?
            .map(OsString::into_string)
            .transpose()
            .map_err(|_| format!("the value of `{name}` is not a text."))
    }
}

/// The kind that is no program, and what it is written in.
const EFFECT: &str = "effect";
const SHADERS: &str = "wgsl";

fn new(words: Vec<OsString>) -> Result<PluginCommand, String> {
    let known = &["--language", "--kind", "--id", "--name", "--publisher"];
    let mut words = Words::read(words, known)?;
    let folder = words
        .word
        .take()
        .ok_or("which folder? Name the one to make.")?;
    let kind = words.text("--kind")?.unwrap_or_else(|| "widget".to_owned());
    let language = match (words.text("--language")?, kind.as_str()) {
        (None, EFFECT) => SHADERS.to_owned(),
        (Some(language), EFFECT) if language != SHADERS => {
            return Err("an effect is written in WGSL: leave --language out.".to_owned())
        }
        (language, _) => {
            language.ok_or("which language? Give --language js, ts, lua, go or rust.")?
        }
    };
    Ok(PluginCommand::New(NewPlugin {
        folder: folder.into(),
        language,
        kind,
        id: words.text("--id")?,
        name: words.text("--name")?,
        publisher: words.text("--publisher")?,
    }))
}

fn project(words: &mut Words) -> Project {
    let programs = words
        .all("--program")
        .into_iter()
        .map(|value| {
            value
                .to_str()
                .and_then(|text| text.split_once('='))
                .and_then(|(system, path)| Some((Some(Target::parse(system)?), path.into())))
                .unwrap_or_else(|| (None, value.into()))
        })
        .collect();
    Project {
        folder: words.word.take().unwrap_or_else(|| ".".into()).into(),
        programs,
    }
}

fn check(words: Vec<OsString>) -> Result<PluginCommand, String> {
    let mut words = Words::read(words, &["--program"])?;
    Ok(PluginCommand::Check(project(&mut words)))
}

fn pack(words: Vec<OsString>) -> Result<PluginCommand, String> {
    let mut words = Words::read(words, &["--program", "--key", "--out"])?;
    let key = words.one("--key")?.ok_or(
        "which key? Give --key and the file of your secret key. `or plugin key <file>` makes one.",
    )?;
    Ok(PluginCommand::Pack {
        out: words.one("--out")?.map(PathBuf::from),
        key: key.into(),
        project: project(&mut words),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(line: &str) -> Result<Command, String> {
        parse(line.split_whitespace().map(OsString::from))
    }

    #[test]
    fn each_command_is_read() {
        let plugin = |command| Ok(Command::Plugin(command));
        assert_eq!(
            read("plugin add ./mine"),
            plugin(PluginCommand::Add("./mine".into()))
        );
        assert_eq!(
            read("plugin delete Notes"),
            plugin(PluginCommand::Delete("Notes".into()))
        );
        assert_eq!(read("plugin list"), plugin(PluginCommand::List));
    }

    #[test]
    fn help_is_given_at_every_level_and_the_version() {
        for line in ["", "--help", "help", "-h"] {
            assert_eq!(read(line), Ok(Command::Say(HELP.into())));
        }
        for line in [
            "plugin",
            "plugin --help",
            "plugin help",
            "plugin add --help",
        ] {
            assert_eq!(read(line), Ok(Command::Say(PLUGIN_HELP.into())));
        }
        for (line, help) in [
            ("plugin new --help", NEW_HELP),
            ("plugin key -h", KEY_HELP),
            ("plugin check --help", PACK_HELP),
            ("plugin pack mine --help", PACK_HELP),
        ] {
            assert_eq!(read(line), Ok(Command::Say(help.into())));
        }
        let Ok(Command::Say(version)) = read("--version") else {
            panic!("the version")
        };
        assert!(version.contains(env!("CARGO_PKG_VERSION")));
    }

    #[test]
    fn a_mistake_is_said_with_where_to_look() {
        for (line, said) in [
            ("plugins", "unknown command `plugins`"),
            ("plugin install x", "unknown command `plugin install`"),
            ("plugin add", "which plugin?"),
            ("plugin delete", "which plugin?"),
            ("plugin add C:/my plugin", "in quotes"),
            ("plugin list all", "takes nothing"),
            ("plugin key", "which file?"),
            ("plugin new", "which folder?"),
            ("plugin new mine", "which language?"),
            ("plugin new mine --language", "needs a value"),
            ("plugin new mine --langage js", "unknown option `--langage`"),
            ("plugin new a b --language js", "in quotes"),
            ("plugin new a --kind x --kind y --language js", "twice"),
            (
                "plugin new a --kind effect --language js",
                "leave --language out",
            ),
            ("plugin pack mine", "which key?"),
            ("plugin check --key x", "unknown option `--key`"),
        ] {
            let wrong = read(line).unwrap_err();
            assert!(wrong.contains(said) && wrong.contains("--help"), "{wrong}");
        }
    }

    #[test]
    fn the_help_fits_a_terminal() {
        for help in [HELP, PLUGIN_HELP, NEW_HELP, KEY_HELP, PACK_HELP] {
            for line in help.lines() {
                assert!(line.len() <= 80, "{line}");
            }
        }
    }

    #[test]
    fn what_an_author_asks_for_is_read_in_any_order() {
        assert_eq!(
            read("plugin new --kind=source mine --language ts --id org.example.mine"),
            Ok(Command::Plugin(PluginCommand::New(NewPlugin {
                folder: "mine".into(),
                language: "ts".into(),
                kind: "source".into(),
                id: Some("org.example.mine".into()),
                name: None,
                publisher: None,
            })))
        );
        let Ok(Command::Plugin(PluginCommand::New(effect))) = read("plugin new a --kind effect")
        else {
            panic!("an effect")
        };
        assert_eq!(
            (effect.language, effect.kind),
            ("wgsl".into(), "effect".into())
        );
        let Ok(Command::Plugin(PluginCommand::Pack { project, key, out })) = read(
            "plugin pack --key my.seed --program windows-x86_64=a.exe --program odd=b --out c",
        ) else {
            panic!("a package")
        };
        assert_eq!(
            (key, out, project.folder),
            ("my.seed".into(), Some("c".into()), ".".into())
        );
        assert_eq!(
            project.programs,
            [
                (Target::parse("windows-x86_64"), "a.exe".into()),
                (None, "odd=b".into())
            ]
        );
    }
}
