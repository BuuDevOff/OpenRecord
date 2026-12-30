//! What the command line asks for.

use std::ffi::OsString;

/// What to do.
#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    /// Print this and nothing else.
    Say(String),
    /// Something with the plugins.
    Plugin(PluginCommand),
}

/// What to do with the Marketplace's list.
#[derive(Debug, PartialEq, Eq)]
pub enum PluginCommand {
    /// Add the plugin of a link, a folder or a file.
    Add(OsString),
    /// Take one out.
    Delete(OsString),
    /// Show them.
    List,
}

const HELP: &str = "\
Open Record from the command line.

Usage: or <command>

Commands:
  plugin       Manage the plugins you add to the Marketplace

Options:
  -h, --help     Show this help
  -V, --version  Show the version

Run `or <command> --help` for more about a command.";

const PLUGIN_HELP: &str = "\
Manage the plugins you add to the Marketplace of Open Record.

Usage: or plugin <command>

Commands:
  add <source>     Add a plugin to the Marketplace
  delete <plugin>  Remove a plugin you added
  list             List the plugins you added

<source> is one of:
  a GitHub link    https://github.com/owner/name, a release or its file
  a path           a plugin folder or an .orplugin file

<plugin> is its title, its identifier, its link or its path.

Examples:
  or plugin add https://github.com/owner/name
  or plugin add ./my-plugin
  or plugin delete \"My plugin\"

Adding a plugin does not install it. Open Record shows its permissions and
asks you first.";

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
    let rest: Vec<OsString> = arguments.collect();
    if rest.iter().any(|word| word == "-h" || word == "--help") {
        return help();
    }
    let one = |missing: &str| match rest.as_slice() {
        [] => Err(wrong(missing, "or plugin")),
        [word] => Ok(word.clone()),
        // A path or a title typed without its quotes.
        [_, ..] => Err(wrong(
            "too many words. Put a title or a path that has spaces in quotes.",
            "or plugin",
        )),
    };
    Ok(Command::Plugin(match first.to_string_lossy().as_ref() {
        word if is_help(word) => return help(),
        "add" => PluginCommand::Add(one("which plugin? Give a GitHub link or a path.")?),
        "delete" | "remove" => {
            PluginCommand::Delete(one("which plugin? Give its title, link or path.")?)
        }
        "list" if rest.is_empty() => PluginCommand::List,
        "list" => return Err(wrong("`list` takes nothing after it.", "or plugin")),
        word => {
            return Err(wrong(
                &format!("unknown command `plugin {word}`."),
                "or plugin",
            ))
        }
    }))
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
        ] {
            let wrong = read(line).unwrap_err();
            assert!(wrong.contains(said) && wrong.contains("--help"), "{wrong}");
        }
    }

    #[test]
    fn the_help_fits_a_terminal() {
        for line in HELP.lines().chain(PLUGIN_HELP.lines()) {
            assert!(line.len() <= 80, "{line}");
        }
    }
}
