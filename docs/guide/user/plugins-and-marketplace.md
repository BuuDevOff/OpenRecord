# Plugins and the marketplace

Part of the [Open Record user guide](../user-guide.md).

**In short: Settings > Plugins installs a plugin you already have as
files, and updates, takes back or uninstalls it. The Marketplace tab
installs those of Open Record's registry, and those you add with the
[`or` command](#the-or-command). You are warned before a plugin nobody checked
is installed.**

## What a plugin is

There are two kinds, and Open Record says which before it runs one:

- Most plugins are separate programs that Open Record starts and talks
  to. Such a plugin runs on your computer with your rights: it can read
  your files and use the network. Install one only if you trust
  its publisher.
- Some **run in a sandbox** inside Open Record. Such a plugin can do only
  what its permissions say, such as showing notifications. It cannot read
  your files or use the network, and Open Record stops it when it takes
  too much time or memory.

Open Record checks each plugin's files and its publisher's
signature before it starts it, and on Windows runs a program with a memory
limit and a share of the processor, ended with Open Record.

A plugin that provides a video source, a picture or a text, is shown in a
scene: in Production, add a **Plugin** source and pick it in the item's
menu. A plugin that provides an audio source is heard in the mixer: turn
it on, then add it in Settings > Audio > **Sources**
([Audio routing and the mixer](audio.md#inputs)). A plugin that changes the
sound is offered in the [effects of the mixer](audio.md#effects). A plugin
that changes a picture is offered in the filters of a source, for a camera, an
image or a video file, not yet for a display, a window or a game. A plugin
that receives your stream is a channel: add it in Settings > Destinations,
with **Plugin**. It has no stream key.

## Who checked a plugin

- **The registry.** Plugins of <https://openrecord.studio/plugins/> were checked
  and accepted by a person. The Marketplace tab installs them.
- **A publisher you trust.** Their keys are listed in `plugin-trust.json`, in the
  plugins folder (**Open plugins folder**, in Settings > Plugins, opens it); the
  [plugin SDK guide](../plugin-sdk.md#signing-and-trust) shows its format. You
  edit the file, then start Open Record again. When it has a mistake in it, the
  Plugins page says that it could not be read: nobody is trusted until you
  correct it.
- **Nobody.** Open Record warns you before it installs such a plugin. Install it
  only if you know where it comes from.

## Installing a plugin

A plugin comes as one file whose name ends in `.orplugin`, or as a
folder. A folder sent to you in a zip has to be extracted first; an
`.orplugin` file does not.

1. In **Settings > Plugins**, choose **Install from a file…** and pick the
   `.orplugin` file, or `openrecord-plugin.json` in the plugin's folder.
2. Open Record checks every file and shows what it found: the publisher,
   the version, the plugin's identifier, whose key signed it and each
   permission it asks for (such as **Switch the live scene**, **Show
   notifications** or **Provide a video source**). Nothing has been
   written yet.
3. Tick **I understand and want to allow this**, then **Allow and
   install**. **Cancel** or Escape installs nothing. For a plugin nobody
   checked, a warning says so and the box is **I understand the risk and want to
   install it**.

The plugin is installed turned off.

A package is refused, with the reason, when its signature does not match, when
the registry gives its identifier to another publisher, when a file is missing, was added or was
changed after it was signed, when the registry withdrew its version, when
it is in a newer format than this version reads, or when it needs another
version of Open Record or another system.

## Installed plugins

**Installed plugins** lists each plugin with its publisher, version, how
it runs, its **Permissions**, and its state: **Off**, **Starting**,
**Running**, stopped and starting again soon after a fault, or on and
waiting for the next normal launch after one in safe mode.

- **Turn on…** shows the permissions again and asks for the same box
  before **Allow and turn on**. **Turn off** stops the plugin.
- **Update from a file…** picks another version of the same plugin and
  shows it as above, with the permissions it adds marked as new. The
  version it replaces is kept.
- **Go back to** the version kept removes the newer one. If that version
  needs a permission the newer one did not ask for, the plugin stays off
  until you install it from its file again.
- **Uninstall…** removes the plugin's files. The data it saved is kept
  unless you tick **Also delete the data it saved**.

A plugin whose files can no longer be read is listed by its identifier:
install it again from its file, or uninstall it. When some files of a
plugin could not be removed, because another program holds them, the page
says so.

A plugin that is on is stopped before its files change, and after an
update or a return to the version kept it is started again.

The plugins you turned on start again at the next launch, except in
[safe mode](recovery.md#when-open-record-itself-crashes). When a plugin
stops unexpectedly, a notice says so and Open Record starts it again in
a moment; after 4 stops in 10 minutes it is turned off, and you can turn
it on again on this page.

The plugins, their data, the marketplace's list and the publishers you trust
are all in one folder, `plugins`, in your settings folder. When that folder or its `plugins.json` cannot be read, the page
says so, no plugin runs, and Open Record leaves the files as they are.

## News from your registry

The Plugins page has a panel **News from your registry**. It says which of your plugins have a
newer version and which the registry withdrew, from the list last read.

- **Check for updates** reads the list again. Opening the page does not:
  nothing connects before you press a button.
- **Update to…** downloads the new version and shows it there, with the
  same question as for a file.
- A withdrawn version is turned off when the list that withdraws it is
  read, and cannot be turned on again. Update the plugin, or uninstall it.

## The Marketplace tab

The tab has two pages. **Discover** puts one plugin forward, then shows rows of
cards: what is trending, what is new, what was updated and each category, once
the registry has enough plugins to fill them. Press a card for the plugin's own
page, with its pictures, what it does, how often it was downloaded and the
permissions it asks for. **My plugins** shows the plugins installed on this
computer, whether each runs, and its update.

The plugins are those of Open Record's registry, from the last list the tab
read. A company or a community can run its
own registry: named in `plugin-trust.json`
([the format](../plugin-sdk.md#signing-and-trust)), it takes the place of this
one.

- **Read the list**, then **Refresh the list**, connects to the registry.
  Nothing connects before you press it, at the start or when you open the
  tab. With Open Record's registry, the same press also reads the pictures, the
  longer texts, the number of downloads and what is trending from
  openrecord.studio. They stay on your computer, 64 MB of pictures at most, so
  the tab shows them again without connecting. Your own registry has none.
- **Search plugins** looks in names, publishers, descriptions and
  identifiers. The categories, **All**, **Sources**, **Audio effects**,
  **Widgets**, **Destinations** and **Themes**, narrow the list.
- **Install…** and **Update to…** download the plugin, then open Settings
  > Plugins with the same question as for a file: what it is, who signed
  it and what it may do. Nothing is installed before you allow it.

**Added by you**, in **My plugins**, shows the plugins you added with
`or plugin add`, where each comes from, and that nobody checked them. **Install…** asks
the same question, with the warning.

A list that is not signed with the registry's key, is older than the last
one or has expired is refused, and the tab says why. A plugin the registry
withdraws is turned off at the next refresh. Above the list, the tab says
which plugins you have were withdrawn or have an update.

**Open Settings > Plugins**, in **My plugins**, leads to the installed plugins: their
permissions, updates from a file, going back and uninstalling.

## The `or` command

The Windows installer adds the `or` command. In a terminal opened after the
installation:

```
or plugin add https://github.com/owner/name
or plugin add C:\path\to\my-plugin
or plugin list
or plugin delete "My plugin"
```

- **`add`** puts a plugin in the Marketplace, from a GitHub repository, one of
  its releases, an `.orplugin` file or a folder. It shows who made it and what
  it asks for, and warns when nobody checked it. It installs nothing: you do
  that in the Marketplace tab.
- **`delete`** takes it out again, by its title, identifier, link or path. A
  plugin already installed stays: uninstall it in Settings > Plugins.
- **`list`** shows the plugins you added.

It also makes plugins, in JavaScript, TypeScript, Lua, Go or Rust. Nothing else
has to be installed for the first three:

```
or plugin new my-widget --language js
or plugin key publisher.seed
or plugin pack my-widget --key publisher.seed
```

- **`new`** starts a plugin that works, from a template. `--kind` chooses what it
  does: `widget`, `source` (not in Go), `audio-effect`, `video-filter` or, in
  Rust, `destination`. It never writes into a folder that has files in it.
- **`key`** makes the secret key you sign your plugins with. One is enough for
  all of them. Keep the file private, and keep a copy.
- **`check`** says whether Open Record would accept the plugin, and what the
  package would hold.
- **`pack`** makes the `.orplugin` file, which you install as
  [any other](#installing-a-plugin) and can give to your users.

`or plugin <command> --help` lists the options. How to write the plugin itself is
in the [plugin SDK guide](../plugin-sdk.md#start-with-the-or-command).

In the Linux archive, `or` is beside `openrecord`; on macOS it is in
`Open Record.app/Contents/MacOS`. Neither is on the PATH: link it there
yourself. In the fish shell, type `command or plugin`, as `or` is a word of its
own there.

The installer putting `or` on the PATH was checked on a test machine, not on a
person's computer. No plugin has been accepted on the site yet.

## Plugins that show your keys

An input overlay or a mascot may ask to **see the keys and buttons you press**.
It is told of them on Windows only, and only while it is shown in a scene.

- **Inputs shown**, in the title bar, says that a plugin sees them, and its
  tooltip says which one.
- Press it, or Ctrl+Shift+F9 in any program, to hide them from every plugin. Press
  again to show them.
- **Hide them before you type a password.** Open Record holds them back by itself
  in its own text fields, in the password fields Windows knows of and on the lock
  screen. It cannot tell a password typed in a terminal, in some games and
  programs, or in a remote computer.

Open Record keeps none of it. A plugin that runs as a program could: allow it only
if you trust its publisher.
