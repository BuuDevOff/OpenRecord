# The supply chain of plugins

Threat model of how a plugin gets from its author to a program that runs
in front of the user, marketplace included (`TASK.md` 12.6). What a
plugin may do once it runs is in
[`../architecture/plugins.md`](../architecture/plugins.md), section 10;
the rest of Open Record is in [`threat-model.md`](threat-model.md).

**Where things stand (2026-12-30, ADR-0448).** Open Record installs packages
the user has as files, or adds with `or plugin add`, and those of its registry.
It ships no plugin and is built with the address and public key of one registry,
the site's; another can be named in `plugin-trust.json`. The list is read only
when the user presses a button (ADR-0320). A package nobody vouches for installs
after a warning. The last section but one says how the site's registry stands
against each requirement.

## The chain

```text
 author's source ─ author's computer ─ publisher key signs ─ package folder
        │                                                        │
        │                         registry: admission ─ index signed ─ hosting
        │                                                        │
        └────────── given to the user as files ──────────────────┤
                                                                 v
     inspect ─ question to the user ─ copy and check ─ installed, off
                                                                 │
             turned on by the user, asked again ─ checked ─ started
```

Everything left of *inspect* is outside Open Record's control. The design
assumes any of it can be hostile and asks two things: did a key of the
registry or one **the user** chose sign these exact bytes, or did the user
accept them after a warning; and did the user say yes to what the manifest asks
for.

## Threats at each step

The tests named are in `crates/plugins` (`src/host/tests.rs`,
`src/host/tests/inspect.rs`, `src/package/tests.rs`, `src/registry.rs`,
`tests/`) unless another place is given.

| Step | Threat | What Open Record does | What is left |
|---|---|---|---|
| Source and build | A dependency of the plugin, or the author's computer, is compromised, and the author signs the result | Nothing can see it: the signature is good. The permission prompt still lists what the plugin asks for, a component is held to it, and on Windows a program plugin runs without privileges and writes in its own folder only (ADR-0269) | It reads what the user can read and uses the network. A registry has to be able to withdraw it (below) |
| Publisher key | The key is stolen or sold | A key signs only identifiers under its prefix (`only_a_trusted_key_signs_and_only_for_its_prefix`), so one publisher's key does not sign another's plugin | Without a registry, only the user can stop trusting it, by taking it out of `plugin-trust.json`: a plugin whose key is gone does not start again (`enabling_checks_the_installed_files_and_the_trust_again`) |
| Package | A file is changed, added, left out or replaced by a link | Every file has its size and SHA-256 in the signed manifest; anything else in the folder is refused (`a_changed_missing_or_extra_file_is_refused_and_nothing_stays_staged`, `a_link_in_a_package_is_refused`) | None known |
| Package | A package in one file names a path outside its folder, holds a link, lies about a size or unpacks without end | The file is an uncompressed tar in one exact form. Every header is compared with the one the signed manifest gives, no name of the archive is used as a path, and the file's length and the 256 MiB limit are checked before anything is written (`an_entry_that_leaves_the_folder_lies_or_is_not_listed_is_refused`, `a_package_that_says_it_is_larger_than_allowed_is_refused_before_it_is_read`; ADR-0346) | None known |
| Package | It is not signed, or signed by somebody else | It is shown as such, with a warning and a box to tick. The host installs nothing without that answer, keeps the hash of the manifest accepted and starts no other in its place (`one_nobody_vouches_for_installs_only_when_accepted_and_only_as_accepted`). Refused outright when its signature does not match, or under an identifier the registry gave to another key (`a_package_nobody_vouches_for_is_read_only_when_asked_for`) | A user who accepts a hostile program runs it with their rights |
| Package | The folder or the file changes between the question and the install | It is checked again while it is copied, and the copy is what is installed; a package that is no longer the one shown is refused, by the hash of its manifest, so another one signed by the same key that shows the same is refused too (`a_file_changed_between_the_question_and_the_install_is_not_installed`) | None known |
| Name | A plugin takes the name or look of a known one | The question shows the identifier and the name the user gave the signing key, not only what the manifest says of itself; format characters are refused in names | Letters of other scripts that look alike are not caught. The key's prefix is what binds an identifier to a publisher |
| Version | An old version with a known hole is offered as an update | The question says that it replaces a newer version (`InstallChange::Older`) | A user can agree. A registry revokes the old version |
| Update | An update asks for more than the version it replaces | It needs every permission again, the added ones marked as new, and nothing updates by itself (`a_running_plugin_is_updated_from_its_row_with_its_new_permissions_marked`, UI) | None known |
| Registry index | It is forged, or signed by a publisher's key | Only a registry key of the user's trust file signs an index, in a context of its own, so a signature cannot move from a manifest to an index (`an_old_expired_or_foreign_index_is_refused`, `a_signature_verifies_only_its_document_and_context`) | The registry key itself (below) |
| Registry index | An old index is served, to hide a revocation | The sequence only grows, and an index expires: past that it vouches for nothing new, while the revocations already seen still count (`a_refresh_that_revokes_disables_the_plugin_and_an_old_index_is_refused`) | The list is read only when the user presses Read the list or Refresh the list, so a plugin withdrawn since goes on running until they do, there or with Check for updates in Settings > Plugins, which then says what was withdrawn: nothing refreshes by itself, and an expired index stops new installs only |
| Shop window | The site shows false pictures, texts or figures beside a plugin (ADR-0453) | They are not signed and decide nothing: the plugins, their names, permissions and files come from the signed list. A picture is read only from the site, by a number and a fixed name (`only_the_sites_own_pictures_are_named`, `crates/updates`) | A false text or picture beside a real plugin can still mislead the user. The question before installing shows neither |
| User's own list | `added.json` names a hostile package | It gives no trust: the package is asked about as any nobody vouches for, and a file from the web is refused when its size or hash is no longer the one added (`what_the_user_added_is_listed_and_given_to_be_reviewed`) | A program of the same user can add an entry; installing it still needs the user |
| Hosting | The server or the network changes a package | The index names the file's size and SHA-256 and the manifest's, and the package is checked as any other (`the_registry_vouches_for_fetched_packages_and_is_kept_across_starts`) | The host sees the address of who downloads what. The app sends no cookie or token, and follows a redirect only to download a file of GitHub (`a_file_is_read_under_the_address_within_its_size`, `crates/updates`) |
| Installed files | They are changed on the disk | They are hashed and their signature checked each time the plugin is turned on and at each launch (`at_start_a_changed_plugin_is_disabled_and_reported`); a program plugin cannot write there on Windows | A restart after a crash, within seconds, does not hash them again. Whoever can write there as the user can already run programs as the user |
| Trust file | A program adds its own key to `plugin-trust.json` | Nothing: same user | Same answer. It is not a boundary |

## Every way a plugin's code can start

A plugin's code runs only from `Supervisor::poll`, on a supervisor made by
`PackageHost::supervise`, which checks the installed files, the signature
and the permissions first. Four callers reach it:

| Caller | What came before | Shown by |
|---|---|---|
| `set_enabled(id, true)` | The user ticked the box and chose Allow and turn on | `a_plugin_is_turned_on_only_after_its_permissions_are_allowed` (UI) |
| `start_enabled`, at launch | The user turned it on in an earlier run. Never on a safe start | `a_launch_with_no_plugin_turned_on_starts_nothing`, `safe_mode_starts_no_plugin_and_keeps_them_turned_on` (desktop) |
| `install` of another version | The plugin was on, and the user allowed the new version's permissions | `a_running_plugin_is_stopped_first_and_the_version_in_its_place_runs`, `an_update_on_a_safe_start_does_not_start_the_plugin` |
| `roll_back` | The plugin was on, and the user agreed. A version that needs a permission the newer one did not comes back off | `an_update_keeps_one_version_to_roll_back_to`, `going_back_asks_first_and_says_when_the_plugin_stays_off` (UI) |

A component's code runs inside Open Record, in its sandbox, from the same
place (ADR-0311). It is compiled when its package is checked, once the
signature and hashes are good, and not run.

A new plugin is installed off
(`a_reviewed_package_installs_disabled_and_is_remembered`), so installing
one starts nothing. Install and Update in the Marketplace download the
package and ask the same question as a file
(`a_plugin_from_the_registry_is_asked_about_in_settings_before_it_is_installed`,
UI). `or plugin add` writes a list and installs nothing. There is no install
from a web link, a file association or the command line, no automatic update, and no package scripts: a
package holds files, and nothing in it runs because it was installed.

## What a registry has to do before Open Record names one

Requirements for the operator, written before there was one. The site's registry
departs from two, by the owner's decision (ADR-0448): its key is on the server
(1), so whoever takes over the server can sign a list, and an index lives 30 days
(3). It is signed again every day.

1. **Keep the index key off every server.** The index is signed on a
   computer that is not the web host, by at least two people if there are
   two. Up to four registry keys fit in the trust file, so the next key is
   shipped before the present one is retired.
2. **Ship the key with Open Record**, in a release, and never fetch it:
   whoever could change a fetched key would own every index.
3. **Give an index a short life**, seven days at most, and sign one at
   least every two days, revocations or not. That bounds how old a list
   new installs rely on can be. It does not reach a plugin already
   installed until the user refreshes the list.
4. **Bind an identifier to one publisher key on admission**, after the
   publisher shows control of the domain or account it is named after.
   An identifier is never given to another publisher, even abandoned.
5. **Look at what is admitted**: the manifest's permissions against what
   the plugin says it does, names that look like a listed plugin's, and
   for a program plugin its source and how to build it again.
6. **Revoke on the day of a credible report**, the version or every
   version of a stolen key, and say why in public. A revocation is never
   taken back: a fixed version has a new number.
7. **Publish every index it signed**, so that somebody else can see what
   was listed and when.
8. **Keep no account and no log of who installs what** beyond what the
   web host needs to run.

## What stays with the user

Open Record can say who signed a package, that nobody changed it, and
what it asks for. It cannot say that the publisher means well. A program
plugin of a trusted publisher reads what the user can read and uses the
network; the prompt says so before it is installed and again before it is
turned on. A component plugin is held to its permissions, and is the
better answer wherever it is enough.
