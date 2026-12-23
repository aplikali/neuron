# Neuron for macOS

The Rust executable owns the GPUI editor, menu bar icon, input routing, device service and QuickJS runtime.
All commands below run from the repository root.

## Build and launch

```sh
./app/bundle-macos.sh
open target/release/Neuron.app
```

The build script signs ad hoc by default. To keep the same development identity across rebuilds,
put the SHA-1 identifier of your Apple Development certificate on one line in the ignored file
`app/.signing-identity`, or set `NEURON_SIGNING_IDENTITY` for one build. The environment takes precedence.
The script verifies the signature before replacing an existing bundle.

Quit any running copy of Neuron before launching a different build. The app reserves the existing
Stream Deck port on `127.0.0.1:47811` before starting the engine to prevent a second input tap.
If the port is occupied, free it and choose **Réessayer**. The editor uses direct Rust calls.
External programs can still use the [local commands](../../docs/remote.md).

The identifier is `com.aplikali.neuron`. Profiles, settings, scripts, shortcuts and backups stay in
`~/Library/Application Support/com.aplikali.neuron`. In System Settings → Privacy & Security, grant
**Neuron** Accessibility for routing and Input Monitoring for device access. Neuron checks both
before creating the engine or scanning HID devices. Choose **Vérifier l’accès** after a permission change.
On first use, select **Tester pendant 15 s**, then confirm with a click. A separate timer pauses
routing if the click never comes. A successful confirmation creates `.input-confirmed-v1` in the
configuration folder. If macOS disables the tap or withdraws access, Neuron pauses and clears
that confirmation. **Retester pendant 15 s** in the sidebar or menu runs the same guarded trial.
A safety stop survives a profile change or reload without changing the saved pause preference.
A remote resume cannot bypass this check. The offline demo skips the permission checks and live routing.

Closing the window or pressing ⌘W hides the editor and keeps drafts. The menu bar icon opens a menu
with routing status, profile and layer controls, pause, configuration files and quit.
**Appareils** shows the last known connection and battery readings. Select a device to reopen its
editor. The sidebar pause button controls the same router in either editing target.
The signed bundle on macOS 13+ offers **Ouvrir à la connexion**. Enabling this is optional. If macOS
requires approval, follow the link to Login Items from the same menu. **Ouvrir Neuron**
restores the editor. **Quitter Neuron** or ⌘Q stops the engine after checking for unsaved changes.
The first inventory runs in the background. Return to the editor or press ⌘R for a new scan. The
foreground window refreshes every 20 seconds. Automatic updates wait while a chooser, dialog,
simulation or save is active. Once the editor is free, it picks up pending changes from
the engine cache without waiting for the next scan. If you request a full scan during a read,
Neuron runs one scan afterward, even if you pressed ⌘R several times. Scanning and previewing
do not write to devices.

## Editor preferences

Open **Réglages** in the sidebar or press ⌘, (Command-comma) in the editor. Close any open
dialog, picker or shortcut panel first. Use ↑ and ↓ to choose a row, Space or Return to change
it, and Escape to close. Changes apply immediately. The sidebar
sun or moon changes the same theme. Neuron remembers the theme and both notice preferences
in macOS user defaults on this Mac. The demo keeps them in memory only.

Profile and layer notices are off by default. Enable either to briefly show the active name
near the bottom of the screen while routing runs, even with the editor hidden. A profile
change can reset the layer and shows at most the profile notice. Returning to the base layer
within a profile counts as a layer change. Editing a draft, pausing and resuming are silent.
Script messages and lists take priority over these notices. Reloading or unloading scripts
clears their output from the screen. Safety alerts take priority over both.

## Configuration backups

Save any drafts you want to keep. In the live editor open **Réglages** in the sidebar (⌘,) and choose
**Créer une sauvegarde**. Once it finishes, choose **Afficher dans le Finder** to locate
the new folder in `backups/neuron-YYYY-MM-DD-HHMMSS` (UTC) under the configuration folder.
Copies made in the same second get a suffix such as `-2`. Reopen preferences to make another
copy. To protect against disk loss, keep a copy elsewhere.

The folder contains the saved `profiles/*.json`, `scripts/*.js`, `settings.json` and
`shortcuts.json` files that exist. Device names and application links are in settings.
The files are copied verbatim, including damaged files. A symbolic link in place of a
configuration file or folder stops the backup. The copy is local and unencrypted. Keep it
private, as it may contain scripts, device serial numbers and personal shortcuts.

Drafts, macOS preferences and permissions, input confirmation, onboard device memory and
previous backups stay separate. The offline demo cannot make a configuration backup.
If Neuron stops unexpectedly during a copy, ignore any hidden `.neuron-*.tmp` folders.
They may be incomplete.

### Unreadable settings

If `settings.json` cannot be read at launch, Neuron renames it to
`settings-unreadable-YYYY-MM-DD-HHMMSS.json` (UTC) in the configuration folder and starts paused
with the default settings. The menu says **Configuration partiellement illisible**. In the editor, hover over
**Erreur de lecture** to see the name of the file and what is wrong with it.

To get your settings back, choose **Quitter Neuron**, fix the renamed file, name it `settings.json` again in
place of the new one and reopen Neuron. To keep the default settings, resume routing. The renamed file stays until
you delete it.

### Recover a trusted copy on this Mac

Quit Neuron from the menu bar and hold **⌥ Option** while opening the app. You can also
launch the recovery screen explicitly from the repository root.

```sh
open target/release/Neuron.app --args --restore
```

Recovery reserves the same local port as the GPUI engine and refuses to proceed if the
port is busy. Quit the legacy Tauri app as well and keep it closed during recovery, since
it can run without that port. Holding Option at login also selects recovery. To return to
normal startup, quit and relaunch without Option. Recovery skips permission prompts,
device access and input routing. Demo and screenshot modes take precedence.

1. Select a dated local copy with the mouse or ↑/↓ and Enter. **Voir la sauvegarde** reveals
   the folder in Finder. Inspect it before proceeding, especially the scripts and device
   profile choices. Restored scripts can run during the next input trial.
2. Review the files to add, replace and remove. Files absent from the backup are removed
   within the four categories above. Unrelated files stay in place. Press Escape to return.
3. If you trust the copy, check **Je fais confiance à cette sauvegarde** and choose
   **Restaurer** (Space, then Enter). Leave the files alone until the operation finishes.
4. **Voir la copie de secours** reveals a fresh backup of any previous configuration.
   To undo, select that copy in recovery if it passes validation. A safety copy preserves
   damaged files too. If any file fails validation, use the manual procedure below.
   Quit and reopen normally for a new 15-second trial.

Recovery checks the saved JSON, compiles JavaScript modules without running them and
refuses symbolic links or changes since the preview. It cannot verify script behavior,
device memory or the origin of a folder. There is no integrity manifest, so check the
removals carefully if files may be missing. If installation fails, Neuron attempts to put
the original files back. A forced quit or power loss can interrupt a multi-file restore.
Reopen recovery and inspect the safety copy before starting routing again. If rollback
fails, **Voir le dossier de configuration** locates the folder containing both paths in
the error message. Use ⇧⌘. in Finder to see the hidden `.restore-*.tmp` folder. Its
`originals/` subfolder holds files moved aside during installation. A forced quit may
also leave such a folder. Keep it until you have verified your files.

### Manual recovery and rollback

Use this procedure if you need to salvage individual files from a damaged copy.

1. Inspect the saved files first. JavaScript modules can run on launch, and settings can
   switch device profiles when routing starts. Only use a backup you trust. Check that the
   referenced slots still contain the expected profiles or layers on each device. If you have
   several identical devices, check their USB connections against the saved configuration.
2. Locate `~/Library/Application Support/com.aplikali.neuron` with ⇧⌘G in Finder. Quit
   Neuron completely. If the engine is running, choose **Quitter Neuron** from the menu bar.
3. Move the current `profiles`, `scripts`, `settings.json` and `shortcuts.json`, if present,
   to an empty folder outside Neuron for rollback. Leave `backups` in place. Use ⇧⌘. in Finder
   to show hidden files and move `.input-confirmed-v1` out too if present.
4. Copy the four items present in the trusted backup into the configuration folder. Keep
   missing items absent. Relaunch Neuron and use the 15-second trial to check your controls.
5. To roll back, quit and repeat steps 3–4 with the original files from step 3. Keep the
   confirmation marker out of the restored configuration so the trial runs again.

## One device, two editing targets

Choose a device in the sidebar. The top bar's **Profil Neuron** and layer selectors apply across
all devices. The bar above the diagram chooses the editing target and native preview independently.

- **Neuron** shows the result after applying the selected Neuron layer. Click a control to assign
  keys (⌘K), a mouse button, scrolling, media, text, a profile switch, a device command, a script or a layer action.
  Unassigned controls keep their onboard action or the closest binding in a lower Neuron layer.
- The device tab (**Basilisk**, **Naga**, **Defy** or **Tartarus**) shows the actual device assignments and any pending native
  edits. Changing the editing target preserves the device, slot, native layer and Neuron selection.
- **Liste** shows the native and effective actions side by side in Neuron mode. **Schéma** uses
  the same controls. Click an input or press Enter to open its menu. Pick an action directly or
  type to filter the available choices. For example, `volume` finds **Média** and `dpi` finds
  device commands. Use ↑ and ↓ to move, Enter to select and Escape to return to the diagram.

The preview includes unsaved native changes. A Neuron binding follows a **device and signal** across
native slots and layers. Two controls sending F13 on one mouse share the same action. F14 is independent.
Neuron never infers Hypershift from a device event. Internal actions and chords have no single signal to
bind. Transparent Defy keys use the keyboard reading. A newly staged transparent key needs a fresh
reading after it is written before Neuron can resolve it. See [layers](../../docs/layers.md).

### Standard keyboard diagram

**Schéma** shows a reference keyboard with the positions Neuron can map. Compact
models may have fewer keys. Click a key or move with the arrows and press Enter.
A green dot marks an assignment. Hover to see the action or use **Liste** to compare
all the assignments. In **Tester**, click the diagram or press a key while the window has
focus. The keyboard simulation uses the physical position when macOS supplies a key code.

Choose **US · ANSI** for a horizontal Return or **FR · ISO** for the Apple French AZERTY
layout with a tall Return, shorter left Shift and French symbols. Both parts of Return
open the same assignment. The built-in keyboard starts in FR when its keyboard driver
reports `KeyboardLanguage = French`. Otherwise the diagram starts in US. Neuron remembers
a manual choice on this Mac for the built-in keyboard and separately for each external
vendor/product pair.

Hover over A on the French diagram, for example, to see its US position Q. The assignment
menu also gives both names. Changing the diagram leaves the macOS input source, output
text and bindings alone. On the French diagram, **Rechercher une touche** (⌘F) puts
the printed legend first. Search for `A` to select the key at US Q, `US A` for the
physical US A position, or `é` and `è` for the 2 and 7 keys. **Liste**, bindings and
action labels still use US positions. The ISO-only position remains available through
the list and search even when the ANSI diagram is selected.

### Caps Lock on standard keyboards

Click **⇪** or search for `caps lock` or `verr maj`. On the Air75 V2, choose **Neuron**
to bind the signal the keyboard sends. **VIA** edits a physical position in keyboard memory.

While routing a profile with a Caps Lock assignment on any layer, Neuron temporarily
remaps Caps Lock in macOS for that keyboard. Pausing or quitting restores its mapping.
After a crash or a forced quit, Caps Lock stays remapped until Neuron opens again and
passes its startup checks.
F20 and the ordinary comma remain separate. A dedicated keypad comma on the same
keyboard will also trigger Caps Lock while the remap is active.

### Built-in Mac keyboard

Choose **Clavier intégré** in the sidebar or search for `MacBook` with ⌘D. Click a key
on the diagram or use **Rechercher une touche**. Try `fleche haut`, `commande droite` or
the name of an assigned action. Enter opens the assignment menu. Changes belong to the
current Neuron profile and layer. The keyboard has no onboard editor or device commands.

The mappings follow US physical positions regardless of the current text input language.
The French diagram places macOS ISO Section (`@`) beside 1 and Grave (`<`) beside
left Shift. Some keys can be absent, such as right Control.
F1–F12 require macOS to send function keys. Fn and media controls are omitted.

The scan and the input service both require a built-in keyboard on an internal FIFO or
SPI transport. They share the profile ID `apple:internal-keyboard` even when the vendor
and product IDs are missing or zero. Discovery and the Caps Lock remap were checked on a FIFO Mac.
SPI detection still needs confirmation.

### External keyboards

Search for `clavier externe` with ⌘D or choose the keyboard by its product name.
**Rechercher une touche** includes the navigation cluster, numeric keypad and F13–F20.
Try `pave 7` for the keypad or `7` for the number row. The list shows standard US
positions macOS can report. Compact keyboards may lack some of them. Fn and media
controls have no entries in this list. These are Neuron profile bindings only.

For the NuPhy Air75 V2, **Schéma** follows the six-row Mac layout, including the
right-hand navigation column and arrow cluster. In the US and French reference
diagrams, Capture and Fn are dim landmarks. **Liste** and search still expose the full
set of supported positions, including keypad keys and F13–F20. Other external models
start with **Complet**. Choose **TKL** to hide the keypad and F16–F20 while keeping the
navigation cluster. Searching for a hidden key opens it in **Liste**. Neuron remembers
the format per vendor/product pair, independently of the US or French legends.

The footer shows the vendor and product ID that macOS uses for routing. Devices with
the same pair share one entry and the same bindings, even across USB and Bluetooth.
A different ID on another transport needs its own bindings. No serial number is used.

Discovery uses the existing HID inventory. It requires a keyboard collection, nonzero
IDs and USB or Bluetooth transport. Razer and Dygma keep their existing handlers.
A keyboard can also expose mouse keys. Neuron checks that the pointer collections
belong to a HID device whose primary usage is Keyboard. A separate or unidentified
pointer requires an explicit keyboard label, except on the wired NuPhy Air75 V2
(`19f5:3246`), which has a separate mouse interface. Mouse and receiver exclusions
still apply. Passive discovery was verified on the Air75 V2 over USB and Bluetooth
Low Energy. Live key routing still needs confirmation on that model.

### NuPhy Air75 V2 onboard layers

Connect one Air75 V2 by USB, select wired mode, close VIA and refresh with ⌘R.
Select the keyboard. The **Neuron / VIA** switch sits next to the device name.
The **Couche** menu (⇧⌘L) previews one of the layers read over USB (0–7 on the
tested unit). Both workspaces keep that selection. Choosing a layer brings back
the keyboard diagram and leaves the active layers on the device unchanged.
On the same USB connection, ⌘R keeps the selected physical key and layer
after a successful reread. Neuron uses the new assignment at that position.
Disconnecting, switching to Bluetooth or replacing the keyboard clears the
VIA selection.

To compare a key, select its physical position on the keyboard diagram in
**VIA** or **Neuron**, then open **Couche** (⇧⌘L). Each row shows the stored
assignment at that position. **▽ Hériter** leaves the result up to the lower
active layers. **Aucune** disables the key. Type `7` or `couche 7` to see layer 7.
Search for `MO(7)` to find layers where that key momentarily activates layer 7.
Combine filters such as `couche 1 MO(7)` to check a specific assignment.
Choosing a row keeps the same position in view without activating the layer.
Escape leaves the preview unchanged. The US and French reference guides and
the list always use the simple layer menu. Looking at a guide keeps the
previous physical selection. Choosing a signal in a guide or the list clears
that selection because more than one switch can send the same signal.

In **Neuron**, click a key on the selected layer to bind its signal. If Insert
was changed to P, that position shows P with a small Ins. Both P keys open the
same Neuron binding, even across VIA layers. **Affectation partagée** lists each
position and layer that explicitly sends the same signal. Filter by physical key
or layer, then select a row to preview that position without activating a layer.
When ⌘F finds a signal sent by several keys on the displayed layer, it keeps
a matching selection or opens the binding without highlighting a key. Choose
a position in **Affectation partagée** to locate the exact switch. **Tester** highlights all
matching positions on the displayed layer because the signal alone cannot
identify a physical key. Inherited and disabled cells have no explicit signal.

Keys without a Neuron signal open
their physical VIA position on the selected layer. A ▽ inherits from the lower
active layers. Select the layer that supplies the key to bind its signal.
The US and French guides and the complete list remain available. On Bluetooth,
use those guides to edit Neuron bindings. Use ⌘R after changes in another configurator.

In **VIA**, use the magnifier or ⌘F to search the displayed layer by physical key
or assignment. Try `MO(1)`, `TG`, `maintenir`, `hériter` or `aucune`. If both Insert
and P send P, searching for `p` shows both positions. Choose a result to highlight
its physical key. Escape cancels the search. Searching uses the last reading and
leaves the keyboard untouched.

Press Enter on a highlighted key or click a physical key to choose a replacement,
a media action, **Aucune** to disable the key, or **Hériter** to fall through to
a lower active layer (above layer 0). Check the position and layer, confirm with
**Écrire sur le clavier**, and keep the cable connected until verification finishes.

To assign a layer key, open **Couche du clavier**, choose an action and select
the destination (0–7). The keyboard runs it when you press the key, even with
Neuron closed. The menu in the header only chooses the layer to edit.

- **Maintenir** (MO) uses a higher layer while held. **Prochaine touche** (OSL)
  uses it for the next key after a tap. Leave the same position transparent
  (**Hériter**) on the destination or repeat the action there.
- **Basculer** (TG) toggles a layer on and off. First assign the toggle on
  the destination itself, then assign it to the same position on a lower layer.
  This keeps the second press available even after releasing Fn.
- **Aller à** (TO) replaces the active overlays. TO 0 returns to the underlying
  base. TO 2 keeps the Windows layer active over it.
- **Base temporaire** (DF) changes the base until power off or another base
  change. Active overlays still take precedence. For TO and DF, first put a
  return key of the same kind on a custom destination, targeting 0 or 2.

**Fn** identifies the physical key. Assignments use QMK notation, so **MO(1)**
means holding the key activates layer 1. To move **MO(1)**, choose its new
position on layer 0 and pick **Maintenir** → **1**.
After the first save succeeds, change the original Fn key. For Windows, use
layer 2 and **Maintenir** → **3**. Removing the last MO(1) on layer 0 or MO(3) on layer 2
requires explicit confirmation. Protected return keys, vendor commands and
codes absent from the picker stay read-only. Neuron does not edit
macros, lighting or firmware. Before each write it compares all layers with the preview,
backs up their raw keycodes in `backups/nuphy-air75-v2-via-*.txt` in the configuration
folder and checks the target again. The backup is a JSON matrix for manual recovery.
If verification fails, refresh with ⌘R and check the actual value before editing again.
See [VIA protocol notes](../../docs/layers.md#nuphy-air75-v2).

## Application profiles

Open the apps you want to link. Choose a saved Neuron profile with ⌘P, then **Gérer le profil →
Applications liées**. Check one or more apps and choose **Enregistrer**. Use ↑ and ↓ to move,
Space to toggle, Return to save and Escape to cancel. A linked app stays in the list after it closes.
Selecting an app already linked to another profile shows which association will be replaced.
Uncheck it and save to remove the link. Unlink a profile's apps before deleting it.

While a linked app is in front, Neuron uses the saved version of its profile across all devices.
Switching to an unlinked regular app or the Neuron editor restores the manual profile. Other
macOS accessory apps, such as temporary launchers, leave the current profile in place.
Selecting a different profile overrides the rule until the next app change. Selecting the
checked profile again leaves the manual choice intact. Focus changes preserve the default
on disk, editor drafts, pause state and onboard profiles.

Every actual profile change releases held outputs, including remapped drags, resets layers
and restarts script modules without their old timers. Switching between apps that use the
same profile preserves these states. If settings changed independently on disk, Neuron
refuses to overwrite them. Restart Neuron to pick up the external changes before retrying.

The menu bar app listens to macOS activation notifications only while links exist. It matches bundle
identifiers, so all windows of an app share one rule. Neuron stores the linked app names, bundle
identifiers and profile IDs locally in `settings.json`. It does not read window titles.

## Global shortcuts

Choose **Raccourcis** in the sidebar. The list is shared across devices and layers. Search by
key, trigger, action or any explicitly selected profile or source device. Combine words in any
order. For example, `creation defy` matches a shortcut scoped to **Création** and **Defy**
even when it includes other profiles and devices. A disconnected source remains searchable
by its saved local name.

Edit an existing shortcut or click **Nouveau**. Choose a key manually or use **Capturer**.
For a modifier on its own, such as a double Shift, use the key list. During capture, Neuron
suspends its shortcuts until the key is captured, the picker closes or the window loses focus.

**Appui** matches the exact combination after Neuron layer mappings. **Relâchement** and
**Double appui** use a single key and let it through. Only a press can hold a layer or DPI.
Limit a shortcut to one or more saved profiles or source devices under **Appliquer à**.
**Tous** includes future profiles or devices. See [shortcut matching](../../docs/shortcuts-and-scripts.md#matching).

**Appliquer** returns the selected action to the shortcut draft. **Enregistrer** (⌘S) saves
the shortcut immediately, independently of profile and device drafts. Conflicting entries with
equal priority are flagged on save. If the file changed on disk, reload the configuration from
the menu bar and reopen **Raccourcis**. The offline demo only keeps changes in memory.

## JavaScript modules

Open **Scripts** in the sidebar. **Nouveau module** (⌘N) starts a draft. Give it a name such
as `tools` without the `.js` extension. The example exports `bonjour`. After saving, call
`tools.bonjour(event)` from a shortcut or a device’s **Associer un script** action.
Click an example on the right to insert code at the cursor. Each module becomes a global.
The engine skips files whose names would overwrite a JavaScript or Neuron global (for
example, `Math.js` or `neuron.js`) and reports the error. Rename those files to use them.

Type `neuron.`, `neuron.hud.`, `neuron.profile.` or `console.` in a module or script action
to see built-in members. Script actions also offer `event.` fields. Keep typing to filter,
use ↑/↓ and Return to insert a name, or press Escape to dismiss the menu. Add the arguments
yourself. Suggestions match the text at the cursor locally without evaluating code or
inspecting module exports. They skip `//` comments and quoted text on the current line.
The editor can still offer names inside block comments or multi-line strings.

- **Vérifier** (⌘Return) checks the syntax with QuickJS without running the module. Runtime
  errors can still occur during loading or when a function is called.
- **Enregistrer** (⌘S) checks and writes only the selected module. Saving or confirming deletion
  reloads **all** modules, resetting timers and state. While paused, loading waits for resume.
  **Only save trusted code.** Top-level statements can run immediately, including calls to
  [`neuron.shell`](../../docs/shortcuts-and-scripts.md#scripts).
- Dots mark unsaved changes. Switching modules, refreshing (⌘R) or returning to the studio
  keeps drafts. If the file changed on disk, save and delete are refused. Copy any edits you
  want to keep before discarding the draft to load the external version.
- Demo changes stay in memory. Only **Simuler** runs a draft in the demo.

### Trying a draft

Open **Scripts**, choose a module and review **Appel d’essai**. Neuron suggests a call for
the first simple named function export when you open the module. You can edit the expression
(for example, `tools.bonjour(event)`), or clear it to run only the module initializer.
The field accepts one expression and keeps your edits when you change the module code.
To use the function on a real key, add the call to a **Script** assignment separately.

Click **Simuler** or press Return in **Appel d’essai** to run a snapshot of the draft and
the expression in a fresh QuickJS context. The sample event is an F13 shortcut press
(`event.combo === "f13"`). Only this module is available. The console marks output and
errors as **Essai**. Each run starts over.

Loading, calling and settling promises share a one-second interrupt deadline. The live
engine budgets each phase separately. QuickJS has a 64 MiB memory limit and a 256 KiB
stack limit during simulation. The preview limits shortcut strings to 256 bytes and
keeps up to 48 messages plus the result and status.

Input, HUD and profile calls only describe their effects. Shell commands and timer callbacks
never run. Immediately settling promises are supported. A promise waiting for a timer stays
pending and the console reports it. The simulation leaves live scripts, the tray error and
files unchanged. Saving a live module can still execute real actions.

### Script console

Expand **Console** below the editor to see recent `console.log` output and errors from
all modules and script actions, newest first. The console works even without a module.
Click a row to copy its message, including line breaks. The eraser clears the history.
The latest engine error stays visible in the console and menu until a successful reload,
even after you clear the history.

The session keeps up to 100 messages in memory and truncates each at a UTF-8 boundary
within 1 KiB. Standard error still receives the original live output. Opening the console
leaves drafts and routing unchanged.

## Editing Neuron profiles

Open the profile selector (⌘P) to create a profile, or use ⌘N with Neuron selected.
**Gérer le profil** offers rename, duplicate, discard and delete. The layer selector (⌘L)
offers the corresponding layer operations. The first layer is the base. White dots mark drafts.

In the Neuron editor, choose **Gérer le profil → Affectations du profil** to review all
explicit assignments in the draft, even if the source device is disconnected. Each assignment
appears once, on the layer where it is defined. **Ancien identifiant** marks an assignment
still keyed by a connection for which Neuron knows individual devices. Search by device,
status, layer, input or action.
Choose a row with the mouse or ↑/↓ and Enter, then confirm **Retirer du brouillon** to remove
that exact entry. Escape cancels. An inherited action or an older binding for the same signal
can become visible again. Use ⌘Z to undo and ⌘S to save the profile.

On the Defy, **Hors schéma** opens **Liste** at the bindings for keys missing from all
known keyboard layers, including pending onboard edits. It also includes bindings for keys
macOS cannot detect, such as F21, so you can remove them. The list shows the selected Neuron
layer and inherited actions. Edit a row normally, or choose **Rétablir la commande native**
on the base layer to remove it. On a higher layer, **Hériter de la couche précédente**
removes just that layer’s override.

Drafts and undo/redo (⌘Z and ⇧⌘Z) are independent per profile and survive inventory scans.
**Enregistrer** (⌘S) writes just the current profile to the shared profiles folder. Deleting a
saved profile removes its file immediately after confirmation. The editor checks the stored
profile before writing. If it changed elsewhere, duplicate the draft to keep a copy or discard
it to reload. The active profile, the last profile and
referenced profiles are protected from deletion.

**Modifier le brouillon** stages the assignment. **Enregistrer** updates the saved file and the
in-process catalogue. Editing the active profile resets routing to its base layer. Saving an inactive
profile leaves it inactive. **Activer** selects a saved profile. Saving and selecting profiles while
paused keeps routing paused. If applying a saved file fails, **Réessayer** checks the file and retries
without duplicating it or overwriting newer edits.

**Saisir du texte** keeps spaces, line breaks and Unicode characters. Return inserts a line break and
⌘Return confirms the draft. The diagram shows a short preview. **Changer de profil Neuron** searches
other saved profiles by name or file ID. Save a new target before assigning it. The binding follows the
file ID across renames. In **Tester**, these actions show their output without typing or switching the
active profile.

**Associer un script** edits a JavaScript function body. Type a call such as `chars.commit()`
or insert a prefix from the buttons below the editor. Module suggestions come from filenames.
Start with a `// Title` comment to name the action on the diagram. ⌘Return checks the syntax
and stages the draft. The check cannot verify that a module loaded or that a function exists.
**Tester** shows the script label without running it. Only assign code you trust. When you
press the bound input with the saved profile active, the [script API](../../docs/shortcuts-and-scripts.md#scripts)
includes access to shell commands.

**Commander un appareil** assigns a command to a Neuron input. For example, choose a Defy key,
search for your Basilisk and choose **Cycle** to advance through its DPI presets. A mouse or
Tartarus V2 Pro can switch to a specific onboard profile. For example, select **Suivant** on
the Basilisk, choose **Commander un appareil → Tartarus V2 Pro** and pick **Profil 3**.
Only slots reported by the target are offered. The original Tartarus Pro has no onboard
profiles. Bluetooth only supports profile switching. A Defy can change
layers or play a stored macro. Selecting a macro shows the keys in order without playing it.
Held modifiers appear with the keys they modify. A modifier pressed and released on its own
can be omitted. The preview skips pauses and does not show how long keys overlap or how
the firmware groups reports.
On an identified Basilisk V3 Pro or Naga V3 Pro over USB or HyperSpeed, pick a number under
**Palier du profil actif** to go straight to that DPI stage. The preview shows the current values.
The binding follows the stage number across profile changes. A missing stage or a pending DPI
hold blocks the change. Saved profiles stay intact. **Tester** only previews the command.

Choose **Maintenir** to hold a DPI value or layer until release.
Wheel ticks only offer commands that complete on press. The
[local API](../../docs/remote.md#hold-a-dpi-value-or-a-defy-layer) lists separate press and release
addresses for DPI and Defy layer holds. It attempts to release a remote hold after 30 seconds.
Physical inputs stay held until you release them.

Editing the draft and using **Tester** leave the hardware unchanged. A disconnected target keeps
its binding. Reconnect it to edit that command, or choose **Changer** to select another target.

### Tartarus V2 Pro commands

With an identified USB keypad on firmware 1.02, **Commander un appareil → Tartarus V2 Pro**
offers four tabs. For example, bind a Defy key to **Dispositions → Suivante** to advance the
keypad without leaving the current Neuron profile.

- **Profils** selects an onboard profile. **Précédent** and **Suivant** wrap around the
  reported profile numbers, skipping empty slots.
- **Dispositions** selects a named keymap by number within the active onboard profile.
  The previous and next choices wrap around the available keymaps.
- **Stick** writes to the displayed profile and keymap only while both are active. On hybrid
  profile 1, select analog, four-way or eight-way input, or cycle through them in that order.
  In analog mode you can also set or toggle the orientation and the left/right assignment.
- **Neuron** saves the output route or extra rotation on this Mac for the active onboard
  profile. Four-way and eight-way input share settings separate from analog input.
  Gamepad output needs OpenJoystickDriver.

The [local API](../../docs/remote.md#tartarus-v2-pro) also lists these commands for the Stream Deck.
The catalogue shows the current profile and keymap in each address that writes a stick setting.

These new commands run once on press after the binding is saved. Neuron checks the current
selection on the keypad first. Keymap and stick changes use the same backup and readback
as the device editor. Wait for the refresh before pressing again. While one of these commands
is running, further requests for any of the new commands are ignored across keypads.

## Controlling a connected device

The status line under the device name shows the active Razer profile or Defy layer,
DPI, connection, battery and polling rate when available. Hover for the full reading.
Open **Réglages** (the gear beside the device name) to switch profiles or layers.
Choosing a profile or layer in the active list switches the hardware immediately, even in the Neuron editor.
**Aperçu** marks the slot being edited when it differs from the active one.

On supported USB and HyperSpeed mice, **−** and **+** move between DPI presets.
To use 2400 DPI between the 1600 and 3200 presets, click the value beside **Sensibilité**,
type `2400` and choose **Appliquer**. This sets the mouse's current sensitivity immediately,
even when you are previewing a different profile. Neuron currently accepts 100 to 30,000 DPI
in steps of 50 on both axes for a live change. A mouse can report other values. Neuron shows
them as read and identifies which axes need editing before you can apply a change.
When a complete live table is available, the editor marks the active stage with a green dot.
Separate X and Y rows appear if any stage has different axes. The table shows the mouse's
reported stages, even when a temporary value in the input fields differs from the active stage.
It stays hidden for incomplete readings and fallback data from a stored profile.

Choose **Séparer X et Y** to start both axes at the value you typed, then edit Y.
Different values open in separate fields. **Lier Y à X** uses X for both axes.
In the live, saved stage and DPI clutch editors, separating again restores your
previous Y text while the linked field still contains the original X text.
If the linked value differs, both axes start from that value. Closing the form
discards the previous text. Only **Appliquer** sends a live change.
Neuron checks the active profile, stage and sensitivity before applying and reads both axes
back afterwards. Direct entry needs a readable live stage table and active profile.

The stored presets stay intact. A preset step, a profile switch or the end of a DPI hold
can restore a preset value. In the demo, stepping away and back returns to 1600 DPI.
For a change only while a button is held, use **Maintenir les DPI** instead.

### Mouse polling rate

On an identified Basilisk V3 Pro or Naga V3 Pro, open **Réglages → Fréquence**
and select 125, 500 or 1000 Hz. **Actuelle** shows the last value reported by the
mouse. Choosing a value only changes the preview. Click **Appliquer** to update
the connected mouse, even if you are previewing another profile in the editor.
The demo offers **Simuler** instead. Bluetooth, unknown rates and unverified
connections do not offer this control.

Neuron checks the port, serial number, active profile and original frequency,
backs up the previous setting under `backups/`, checks again, then sends one
write and reads the rate back. If confirmation fails, refresh with ⌘R before
trying again. The displayed value is the configured rate, not a measurement
of USB traffic. No profile switch or DPI write is involved.

### Local lighting previews

Click the sun by the mouse name or use **Réglages → Éclairage**. The
**Personnaliser** editor opens directly without reading or writing lighting.
Click a zone on the illustration or use the zone selector. **Fixe** shows a
steady color and **Respiration** fades that color in and out. Drag the hue strip, then use the color
field to adjust saturation and value. You can also pick a swatch or type
six hexadecimal digits with an optional leading `#`. **Spectre** cycles
through hues while retaining the previous color for the other modes. The
animation uses a shared clock, respects reduced motion and stops when the
preview closes. Adjust brightness from 0 to 100%. **Éteindre** preserves the
settings for **Allumer**. **Copier sur toutes les zones** copies the selected
zone's color, animation, brightness and on/off state to the visible zones.

The illustration starts from an example or the last design saved on this Mac.
The colors and percentages are schematic. The **Sur la souris** tab keeps its own
last result while the dialog is open. Opening, editing, saving or restoring
a preview never queries the mouse or changes its lighting.

- Closing the dialog keeps an unsaved draft until Neuron quits.
  **Réinitialiser** returns to the example before the first save.
- **Enregistrer sur ce Mac** saves one design per identified mouse in local
  preferences, shared across onboard profiles. **Restaurer** returns the visible
  zones to their saved settings, using the example for any unsaved zone.
- On the Naga, only a detected 12-button plate adds the third zone. An explicit
  brightness or effect reading in the dialog takes precedence over the last device scan.
  Previewing a different button layout has no effect. If the plate is hidden,
  its draft and saved settings are left untouched.
- Run with `--collection` to try both mice. Simulated saves last only for the session.

After a successful reading, **Comparer** shows the last result alongside the
local draft for each zone. Reading effects compares fixed RGB values or
animation types. It cannot verify animation colors, timing or brightness.
Brightness compares the last raw level with the value Neuron would request
on the same 0–255 scale. This compares control levels, not perceived intensity.
The Basilisk reading is from the active stored profile. The Naga reading is
live, and plate brightness remains preview-only. Naga effect readings remain experimental. A plate
missing from the reading never exposes a hidden draft. Switch back to
**Personnaliser** or click a zone's pencil to edit that zone. Use
**Sur la souris** to request another reading.
Comparing never makes another request or applies the design.

**Modèles** opens a shared library of up to 32 named designs on this Mac.
Enter a unique name of up to 40 characters and choose **Enregistrer l’aperçu**.
The library stores a copy of the visible zones separately from the mouse's
saved design. You can duplicate or delete a copy. **Charger** restores the
listed zones into the draft and asks before replacing unsaved edits. Both mice
share the wheel and logo. The base strip and 12-button plate never transfer to
each other. Deleting a copy requires confirmation and leaves the draft intact.

Use **Renommer** to change a name, even in a full library. To edit a design,
load it, adjust the local preview, then return to **Modèles**. Choose **Mettre
à jour depuis l’aperçu** on the desired row and confirm the listed zones.
This option appears only when the shared zones are valid and differ. A hidden
plate or a zone specific to the other mouse keeps its original settings.
A two-zone design stays a two-zone design even when a 12-button plate is present.
Press Enter to confirm a rename or Escape to cancel the current edit.
Neither action changes the draft or the saved per-mouse defaults.

In **Ambiances** (also available from **Modèles → Prédéfinis**), choose a design and review its visible zones.
**Palette** only replaces the colors. A spectrum effect keeps cycling and
uses the new color when switched back to fixed or breathing mode.
**Modèle complet** also turns the zones on and sets their effect and brightness.
**Utiliser dans l’aperçu** changes the local draft only. Hidden plate zones
stay untouched. The six built-ins take no space in the saved library.

**Exporter en JSON…** saves the entire selected model, including any hidden
zone, to a new file. Pick an unused name ending in `.json`. Files contain
the design name, mouse family, zone names, colors, effects, on/off states and
brightness levels. They contain no device ID or profile data. To share a
design, choose a name you are comfortable sharing. If an export is interrupted,
the new file may be incomplete. Choose a fresh name when retrying.

**Importer un JSON…** previews a single design before adding it. A duplicate
name gets a suggested suffix. Choose **Ajouter aux modèles** or press Enter
in the name field to confirm. Escape returns to the list without adding it.
Import does not load the design or replace existing work. Only regular JSON
files up to 8 KiB are accepted. The offline demo simulates both operations
in memory.

To start from a receiver reading, choose **Sur la souris → Lire les effets**.
**Copier les couleurs dans l’éditeur…** appears only for confirmed static colors.
Review the affected zones and select **Copier dans l’éditeur** to set those
zones to **Fixe** with the reported colors. The draft keeps its brightness and
on/off settings. Imported colors become the reference for detecting subsequent
brightness-only edits. Other zones and saved designs stay unchanged. Recognized
[effect formats](https://github.com/gh123man/OpenSnek/blob/9fc182bc7f5953020f9377523cdb5b2385e5149e/docs/protocol/USB_PROTOCOL.md#L572-L596)
include off, breathing, spectrum, wave and reactive. **Autre effet** indicates
an unrecognized format. Animated effects never contribute an inferred color.

### Applying live lighting on HyperSpeed receivers

In **Personnaliser**, select a zone and choose **Appliquer sur la souris…**.
This reads the current lighting and the active stored profile. Choose the
selected zone or **Toutes les zones**. Each visible zone uses its own draft.
For a uniform design, use **Copier sur toutes les zones** first.
This preselects all zones in the review while the copied values still match
and the operation is supported on all of them.
Selecting another zone, changing tabs or reopening the editor resets the scope.
Changing only brightness or power proposes **Luminosité**, preserving the
effect. Cancelling and reopening keeps this intent. A copy takes changes to
the other zones into account. A brightness-only edit on the Naga plate
stays local and cannot start a review. Animations
are preview-only. For a fixed color the Naga otherwise defaults to color only.
Its wheel and logo also support brightness.
Only the [12-button side plate](https://www.razer.com/gaming-mice/razer-naga-v3-pro?page=tech-specs)
has lighting. Its brightness control is unavailable pending verification.

- **Couleur et luminosité** applies both settings. **Couleur** preserves
  the current level. Both require enabled zones in **Fixe** mode.
- **Luminosité** preserves the current effect. Turning off a zone in the
  draft sets its requested level to zero. Levels are mapped linearly from
  0–100% to 0–255, rounded to the nearest byte. This describes the control
  value, not measured light output.
- Review the changes, then explicitly click **Appliquer sur la souris**.
  The demo simulates changes in memory. Loading or saving a design, changing
  the selection or comparing zones never sends a write.
- **Continuer à modifier** reopens the same mouse's draft after success
  without reusing the previous reading. **Terminer** closes the dialog.

Only the Basilisk V3 Pro (00ab) and Naga V3 Pro (00e8) receivers are eligible.
On 2026-12-21, direct reports to bank zero were visually confirmed with fixed
#FF0080 on the wheel and logo of both mice, the Basilisk base and the Naga
12-button plate. The Basilisk's three live levels were set to 84. On the Naga,
the wheel and logo each went from 84 to 128 and back on bank zero with
the six-button plate installed. Each readback matched and the effects and
profile 5 were unchanged. Neuron uses those same wheel and logo controls
with other plates. Those combinations and the Naga brightness endpoints
(0 and 255) have not been tested on hardware. Automatic dimming can change
a live level and invalidate the review. The integrated UI was tested in simulation.
No persistence across power cycles is assumed.

In the same probes, stored effect reads still returned spectrum on Basilisk
profile 3 (all three levels 0) and Naga profile 5 (levels 84) while bank zero
returned pink on the edited zones. Effect responses start with zero regardless
of the bank requested. The leading zero is not a bank identifier.
The review reads and verifies the two sets of responses separately.

Neuron checks the port, serial, active profile, plate and raw states of all
visible zones. It backs up both banks under `backups/razer-lighting-*.txt`
before writing and rechecks them before and after each change. Writes only
target bank zero. A failed check stops the operation without retrying or
automatically replaying an effect. Some zones may already have changed.
Wake the mouse, refresh with ⌘R and inspect the lighting before retrying.

The backup records the previous values for reference. Neuron does not
restore effects from this file. To return to an earlier fixed color, enter
its RGB value and review the change again. There is no undo for animations.
Changing profiles or swapping a Naga plate can reset live lighting.
Close the dialog, refresh with ⌘R, then review the retained draft again.
A plate swap never triggers automatic writes. Animations remain local.

### Basilisk V3 Pro brightness and effects

On an identified Basilisk V3 Pro over cable (`1532:00aa`) or HyperSpeed
(`1532:00ab`), open **Réglages → Éclairage → Sur la souris → Lire la luminosité**.
**Profil actif** identifies the numbered onboard slot being read, even
when the editor previews a different slot. Neuron checks the serial number
and active slot before and after the three reads. A change discards the result.
The wheel, logo and base strip show stored brightness on a 0–255 scale.
These bytes do not identify the current effect or the color of each LED.

On the **HyperSpeed receiver only**, **Lire les effets** takes a
separate reading of the effective lighting for those three zones. The
[effect response](https://github.com/gh123man/OpenSnek/blob/9fc182bc7f5953020f9377523cdb5b2385e5149e/docs/protocol/USB_PROTOCOL.md#L591-L596)
does not echo the numbered bank. **Lire les effets** requests bank zero. A
swatch and #RRGGBB require the exact static payload. Other effects have
no inferred color. Incomplete readings or malformed static replies discard
the entire result. These are snapshots of the configuration at read time.
They do not measure light output or track changes made afterwards.

Scans never request brightness or colors. Each button requests only its
own reading and replaces the previous result. Each query is sent once,
without changing the profile or lighting.
OpenSnek documents the [profile banks and lighting zones](https://github.com/gh123man/OpenSnek/blob/9fc182bc7f5953020f9377523cdb5b2385e5149e/docs/protocol/USB_PROTOCOL.md#L535-L563)
and [cable observations](https://github.com/gh123man/OpenSnek/blob/9fc182bc7f5953020f9377523cdb5b2385e5149e/captures/usb/2026-06-17-basilisk-v3-pro-perled/A1-baseline.txt).
Neuron has only been tested in simulation. Use `--demo` and **Réglages → Éclairage** to try both readings.

### Naga V3 Pro brightness and effects

On an identified Naga V3 Pro HyperSpeed receiver (`1532:00e8`), open
**Réglages → Éclairage → Sur la souris** and click **Lire la luminosité**. The wheel and logo
each show the raw level on a 0–255 scale. Neuron checks the fitted plate
during the read and only queries its lighting if it detects the 12-button plate.
The plate preview in the editor has no effect on this check.

**Lire les effets** is a separate, read-only snapshot for the same zones.
Both Naga readings use the live selector zero. On 2026-12-21, changing
selector one on a receiver with profile five active produced a successful
readback on one while the visible effect kept cycling. Switching to zero
changed the visible wheel. The dialog flags this reading as experimental
because the visible state can reset independently of the stored profile.
The wired Naga is unsupported.

Scans never request brightness or effects. Each query is sent once. While the
receiver is busy or returning an earlier reply, Neuron reads up to 20 responses
at 12 ms intervals. A timeout ends the inspection. If the mouse is asleep, wake
it and refresh with ⌘R. Both readings have only been tested in simulation in Neuron.

To try the simulation, run with `--collection`, press **⌘D**, search for **Naga**,
then choose **Réglages → Éclairage → Sur la souris → Simuler les effets**.

### Mouse wheel and power

On an identified Basilisk V3 Pro or Naga V3 Pro connected over USB or HyperSpeed,
open **Réglages → Molette** or **Réglages → Autonomie**. The left column shows the last readings.
Choose a row, preview one change and select **Appliquer**. Choosing another row discards
the preview. Neuron checks the mouse, active profile and original value, saves a backup,
sends one change and reads it back. Press **⌘R** after using a physical switch.
Only readable settings appear. Bluetooth is not supported here.

- **Mode** selects **Crantée** or **Roue libre** for the current session. This leaves the
  saved wheel mode and button mappings alone. Under **Commander un appareil → Molette**
  you can also bind either mode or **Basculer** to an input on any device. The
  [local API](../../docs/remote.md) exposes the same three commands.
- **Smart-Reel** enables automatic switching from tactile to free spin on a fast flick.
  Select tactile mode before changing it. **Accélération** controls accelerated scrolling.
- **Mise en veille** offers 1, 2, 3, 5, 10 or 15 minutes of inactivity.
  **Économie d’énergie** adjusts the battery threshold from 5% to 30% in 5-point steps.
  The mouse handles the transition. These preferences apply to the mouse across profiles.

On the Naga V3 Pro receiver (`1532:00e8`), a live value of `2` appears as
**Précision (48 crans) · à confirmer**. This reading is provisional and read-only.
Neuron cannot select it or switch away from it. Wheel bindings, wheel URLs and
Smart-Reel changes are unavailable while it is displayed. After changing the mode
on the mouse, press **⌘R** to refresh. Acceleration and power settings work as before.

[Razer describes a 48-step precision mode](https://www.razer.com/newsroom/product-news/razer-unveils-the-naga-v3-pro).
A [wireless tester](https://github.com/openrazer/openrazer/pull/2904#issuecomment-5645847015)
confirmed mode `2` physically using an [OpenRazer branch](https://github.com/edualb/openrazer/blob/bfa5299ab66d1a5bdc32c09c5e0f9a1f9ed5d370/driver/razerchromacommon.c#L1498-L1523)
that uses selector `1`. [Neuron's HyperSpeed tests](https://github.com/aplikali/neuron/commit/099a4133ef0146d060222a9c937648d90f840dc8)
on 2026-12-18 found that switching the live mode on selector `0` left selector `1`
unchanged. The meaning of the `02/B0` reply `00 02` on selector `0` still needs
local confirmation.

In `--collection`, press **⌘D**, search for **Naga** and open **Réglages → Molette**
to see the simulated read-only precision reading. The Basilisk still offers both
editable modes.

A rapid second mode change may be acknowledged without taking effect. Neuron checks the
actual mode and reports an unconfirmed change instead of repeating the command.

### Compare onboard mouse profiles

In the Basilisk or Naga editor, preview a profile and choose **Comparer les profils**
from the onboard profile selector or the **…** menu.
The left column follows the preview. Choose another occupied slot on the right.
Neuron reads both stored DPI tables, including the saved stage, and both layers
of button assignments over USB or HyperSpeed. **Différences** keeps unread or
unrecognized entries visible for review. **Tout** includes matching assignments.
The comparison excludes unsaved drafts and live sensitivity. It never activates
a profile or edits the mouse. Close and reopen it to read the profiles again.

Both profile and local copy comparisons let you narrow the list to **Standard**,
**Hypershift** or **DPI**. Choose **Ensemble** to clear this filter. On the
Naga, choose **Dessus**, **Plaque 2**, **Plaque 6** or **Plaque 12** to see
buttons in that area, regardless of which plate is attached. Choose **Tous**
or switch to **DPI** to clear the area filter. The counts of differences and
entries to review follow the filters.

In the native mouse editor, check individual differences or use
**Cocher les visibles** and **Décocher les visibles**. These commands affect
only eligible buttons in the filtered list, including rows you need to scroll
to see. Changing filters keeps your selection. The footer shows how many
checked buttons are hidden and offers **Tout décocher** to clear the entire
selection.

**Ajouter au brouillon** includes all checked buttons, even hidden ones.
The arrow shows the source (right) and destination (left). Changing the source
clears the selection. One undo removes the batch and leaves earlier edits in
place. Saving still requires the normal review and confirmation.

Button rows without a checkbox stay read-only. This includes unsupported
actions, existing edits at the same position, the primary Standard button,
left-click assignments and existing Hypershift access. Hover over a changed
button for details. The entire batch is rejected if a selected value no longer
matches the displayed profile.

When the DPI values differ, **Reprendre les paliers** opens the saved-stage
editor for the left profile with the count and X/Y values from the right.
Finish or clear any button selection first. The editor uses the comparison
reading. If the destination table changes, saving stops and you must reopen
the comparison for fresh values. The destination keeps its own stage
numbering, metadata and saved selection unless its stage is removed.
If any changed axis is outside the editor limits, the table cannot be copied.
Review and confirm separately as for a manual edit. Cancel to leave the
saved stages and any existing button draft untouched.

### Local copies of a mouse profile

In the native Basilisk or Naga editor, preview the desired onboard slot and
choose **Copies locales** from the profile selector or **…**. Neuron reads
the saved Standard and Hypershift assignments and the stored DPI table.
**Créer une copie locale** saves that reading on this Mac. Reopen the panel
to get a new reading. The copy excludes drafts, live sensitivity, lighting
and power settings. It keeps decoded values only. Unrecognized actions and clutches with a zero axis
appear as **Non reconnu** and their payloads are discarded.

**Comparer** shows the slot as read when the panel opened on the left and
the dated copy on the right. Only copies for the same identified mouse,
model, slot and button set are eligible. Matching uses the serial number
across USB ports and across the Basilisk cable and receiver.
Earlier address-only button backups cannot
establish that identity and stay separate. Use the same selection, review and
confirmation steps as when comparing two slots. Opening a copy never switches
profiles or writes to the mouse. Demo copies stay in memory for the session.

Use the pencil beside a manual copy to give it a name of up to 32 characters
and choose **Épinglée** to keep it at the top. Clear the name to show only
the original date. Enter confirms and Escape cancels. Names and pins live in
local Mac preferences. Neither action modifies the copy or automatic backups.
A cable and receiver copy from the same second remain distinct.

On Unix, the panel lists the latest 32 compatible copies. Pins only reorder
this window. Within each group, the latest date comes first.
Neuron stores each copy as a separate `mouse-snapshot-*.txt` JSON file
in the configuration directory's `backups` folder. It only opens regular
files up to 16 KiB, skips invalid copies and refuses symbolic links.
The configuration directory and its `backups` folder must be real directories.
The shared directory limit is 4,096 entries. Saving never replaces a copy.
To free space, quit Neuron and use ⇧⌘G in Finder to open
`~/Library/Application Support/com.aplikali.neuron/backups`. Move old
`mouse-snapshot-*.txt` files to an archive outside that folder. Leave the
automatic backups in place.

### Saved DPI stages

On an identified Basilisk V3 Pro or Naga V3 Pro over USB or HyperSpeed, use
**Réglages → Paliers DPI** for the active profile. To edit an inactive slot,
preview it in the native editor and choose **… → Paliers DPI**. The panel reads
that numbered slot directly. **En mémoire** shows its saved selection and DPI.
**Dernière lecture** shows the last known active profile, live stage and sensitivity.
Temporary DPI can differ even when the stage numbers match. Values with two axes
use X × Y. If the live stage was unavailable, **Palier inconnu** keeps a fallback
table separate from the live reading. **Après écriture** previews the saved
selection in the review. Opening this panel never switches profiles.

Choose one to five stages. Edit linked axes together or use **Séparer X et Y**
for a single stage. Neuron accepts 100 to 30,000 DPI in steps of 50 for new or
changed axes. For example, if a stage holds 425 × 400 DPI, you can keep X at 425 and
change Y to 450. Linking Y to X would copy 425 to Y, so the editor flags Y
on that stage before review.

New stages start at 1600 DPI. Reducing the count removes stages from the end.
If this removes the saved selection, the last remaining
stage becomes the saved selection. **Vérifier** shows the changes before
**Écrire sur la souris**. **Retour** keeps your edits. Closing the dialog drops
them. The demo keeps simulated changes in memory only.

Before editing, choose **Sauvegardes** to browse the latest 32 compatible
pre-write copies for this mouse and slot, newest first. Each row shows the
UTC time and the stages in order, as X × Y. Neuron matches the serial number
and model, so a Basilisk can move between its cable and receiver. **Charger**
puts only the stage count and axes in the editor. Browsing and loading leave
the mouse untouched. The current profile keeps its stage numbering, opaque
data for retained stages and saved selection, subject to the count rule above.
Review the changes and confirm as for a manual edit.

Backups are unavailable while you have edits. This includes a separate Y
value kept for **Séparer X et Y**. Neuron skips unreadable,
inconsistent or unchanged copies and changes outside the editor limits
(100–30,000 DPI in steps of 50 per changed axis). It reads regular files
up to 4 KiB in `backups/` and stops if the directory exceeds 4,096 entries.
The local reader requires Unix directory handles and rejects symbolic links
for the configuration directory, the backup directory and the backup files.
The demo offers sample rows without reading local backups.

The device thread checks the USB port, serial number, active slot, target slot
and original table. Release any held DPI action before saving. Neuron saves a
dated copy of the old table under `backups/`, checks again, then writes once
and reads the profile back. It leaves the live table alone. The mouse may
keep its current sensitivity until you switch away and back. If verification
fails, reopen the saved stages to check the actual values before editing again.
Creating a new profile still copies the live stages to its new slot.

To tell two identical mice apart, choose **Renommer l’appareil** in the gear menu.
If the device has no active controls, use the pencil beside its name. The name is local
to Neuron on this Mac. You can still search by model. Clear the field and choose
**Rétablir** to restore the model name. If a sleeping mouse has moved to a new USB
port, wake it so Neuron can confirm its identity before you rename it.
Demo names last only for the current session.

### Automatic profiles and layers

Open **Réglages → Changement automatique** on an identified device with readable slots.
Pick an onboard profile or Defy layer for each transition. Use ← and → to move between
columns and ↑ and ↓ to change a selection. Press Return to save or Escape to cancel.
Saving stores the rule on this Mac and leaves the active slot and the editor preview alone.

- **Lancement ou reprise** applies when routing starts or resumes. The default keeps the current slot.
- **Pause ou arrêt de Neuron** applies when routing pauses or Neuron quits. By default Neuron
  restores the previous slot only if the device is still using the slot Neuron activated.
  Closing the editor window leaves routing active.

Manually activating a slot or requesting deletion of an inactive profile cancels pending
switches and the return to the previous slot for that device. The saved rule stays in place
for future transitions.

If a saved slot is missing, it appears as **Indisponible**. You can change the other column
without losing that choice. When a Razer device confirms that the slot is missing, Neuron
stops retrying that switch. The saved rule applies again on the next matching transition.
Sleeping or unreachable devices still get a retry every 30 seconds until the transition changes.
In the demo, rules last only for the current session.

## Editing onboard memory

Select the device name beside **Neuron**. The controls to its right preview a slot without activating it.
The Basilisk V3 Pro, Naga V3 Pro, Defy and both Tartarus models have diagrams. **Liste** also
includes controls such as the underside profile button. On the Naga, the thumbnails below the mouse switch
between **Dessus** and the 2, 6 and 12 button side views without changing hardware.
For the Naga V3 Pro over HyperSpeed, a green check marks the plate reported by the last scan.
Press **⌘R** after a swap. This keeps the current preview and selected button, even when
editing another plate. **Aucune plaque** means the receiver confirmed removal.
**Plaque non identifiée** means the plate could not be read. Neither shows a check.

In either **Neuron** or **Naga**, press ⌘F and filter by **Dessus** or a specific plate.
The check marks the last detected plate. **Aperçu** follows the selected button instead.
Try `installée bouton 1`, `plaque 2 précédent` or `aperçu`. With no confirmed plate,
`installée` has no matches. A number on its own within one plate identifies the physical
button. For instance, `plaque 12 2` selects button 2. In both views, `brouillon` finds
pending native edits. Filters keep your search text and preview. Escape cancels, and
choosing a result highlights that physical button in the current diagram or list.

Select a button on the drawing or its label. Each Tartarus has enlarged thumb controls beside the device, with
separate wheel controls on the Pro. The Tartarus Pro has fixed signals and only
shows the Neuron editor. The Tartarus V2 Pro exposes its fixed onboard profile slots and a thumbstick.
Stick directions use the same Neuron layers as the keys. See [Tartarus V2 Pro stick](#tartarus-v2-pro-stick)
if directions work but the click does not.

Use **Rechercher** (⌘F) to find a control in the displayed native layer.
Search by control name, physical Defy position (for example `touche 71`) or
assignment. The results include pending edits. Type `brouillon` to see just
those edits, or `brouillon 2400 dpi` to narrow them down. Choose a result to
highlight it in **Liste**, then press Enter to inspect it. Escape cancels the
search. The device keeps its active profile, keymap and layer.

When there are pending edits, **Brouillons natifs** appears below the device list.
Choose a draft to compare the original assignments with your edits. Each Razer draft
belongs to one device and profile, and to one keymap on the Tartarus V2 Pro. A Defy
draft covers all its layers. Choose **Afficher** beside a change to select its
control and layer in the native list. Press Enter to edit it. An inactive mouse
profile opens as a preview. On a Tartarus V2 Pro, the profile and keymap must
already be active. Refresh with ⌘R after switching them on the keypad.

**Abandonner le brouillon** drops only the displayed
draft and its undo history. This also works for disconnected devices and inactive
keymaps. Reviewing and discarding drafts never switches profiles or writes to a device.

- On Razer devices, open the onboard profile name or press ⇧⌘P. Type `3` or
  `profil 3` for slot 3, or search by a custom name such as `FPS 3`. Use `actif`
  for the active slot on a connected device, `dernière lecture` for the last known
  slot on an unavailable device, or `brouillon` for profiles with pending edits
  on this device. **Standard** and **Hypershift** are read on demand.
  Open an editable button to see both assignments. A check marks the layer being
  edited and a dot marks a pending change on that button. Choose the other row
  to preview the same button on that layer. This keeps the current profile and
  keymap and leaves the device untouched. Selecting a profile in **Réglages**
  uses the saved mappings on the device, even when the editor has a draft.
- On an identified USB Tartarus V2 Pro running firmware 1.02, open a key in the
  active onboard profile. Choose **Standard** or **Hypershift**, then **Lire les seuils**.
  **Activation** and **Relâchement** show the two raw decimal values recorded for
  that key on the displayed keymap and layer. There is no calibration for physical
  travel or evidence of Rapid Trigger in these bytes. **Relire** requests a fresh
  reading. To compare layers, select the other layer in the same inspector and choose
  **Lire et comparer**. Only this click reads the second pair. The table shows both
  readings in Standard then Hypershift order, with the current layer highlighted.
  These are successive readings. Changing layers clears the displayed values and keeps
  only the previous successful pair for this key, profile and keymap. Closing the
  inspector discards both. If the second reading fails, **Relire** retries that layer
  against the same reference while the inspector stays on that layer.
  If the active and editing keymaps disagree, Neuron refuses the reading and
  leaves both selectors alone. Close the inspector and refresh with ⌘R after a
  change on the keypad. A key can also report no thresholds.
- On a mouse, choose **Fonction de l’appareil** and **Maintenir les DPI** to set the sensitivity
  while the button is down (100 to 30,000 DPI). A new assignment starts at 400.
  **Séparer X et Y** and **Lier Y à X** work as in **Sensibilité**. Existing assignments
  with different horizontal and vertical values open with both fields visible.
  **Défilement continu à gauche** and **Défilement continu à droite** repeat while held.
  For a single horizontal wheel event, use **Souris** instead. Applying these choices only
  changes the native draft.
- If Neuron cannot detect a Razer button on its own, select it in **Neuron**. When the model has
  a suitable signal, the inspector shows which native action it would replace. For example,
  **Préparer F17** stages a change to the DPI button in the displayed profile and layer.
  This opens the native editor. Review the draft, then use **Écrire sur l’appareil** and
  confirm. Return to **Neuron** to assign the signal. Existing Neuron bindings for that
  signal also apply. The active slot stays unchanged. The inspector warns if the button
  will stop activating Hypershift or send the same signal on both layers.
  The shortcut skips the primary click, buttons with pending edits and signals used by another
  button in either layer of the displayed slot. You can still edit mappings manually.
- Use **Nouveau profil natif** to create a mouse profile in the first free slot after
  confirmation. Neuron selects it for editing. **…** shows capacity and lets you
  rename a slot locally or delete an inactive profile after confirmation.
  Neuron backs up the buttons before deleting the profile. Keypads have fixed slots.
  The first Bluetooth mouse slot is protected.
- On the Defy, select a layer (⇧⌘L) and a physical key. In the native key inspector,
  **Toutes les couches** (⇧⌘L) compares that position across the keyboard's layers.
  Search by layer name or assignment. Use `couche 2` for the second layer, even if it has
  a custom name. Combine `active` and `brouillon` to see whether this key has a pending edit
  on the layer reported by the keyboard. If the inventory changes, close the comparison
  with Escape to refresh it. The check marks the preview. Choosing a row
  reopens the same key on that layer without activating it. Escape cancels the comparison.
  **Transparent** shows inheritance without guessing the resulting key. The diagram marks
  dual-function keys with **2×**, one-shot keys with **1×** and lighting effects with **LED**.
  Assign keys, media, layer actions, transparency or disable the key. **Superkeys et macros** reads the keyboard on demand.
  Select a superkey to see what each configured gesture does, or a macro to see its keys in order.
  Layer gestures include the local layer name when available. The preview runs no actions.
  Assignments use the stored number and the definition stays on the Defy.
  **…** lets you name layers locally.
- White dots indicate unsaved changes. Undo, redo and discard apply to one mouse profile,
  one Tartarus profile and keymap pair, or the full Defy keymap. Drafts are held in memory
  across scans and device switches.
  **Écrire sur l’appareil** (⌘S) asks for confirmation before writing the edited profile's
  two layers together or all edited Defy layers. Review the original and proposed values
  for each control. Drafts, search and write reviews spell out track commands and right-hand
  modifiers so you can distinguish them from navigation buttons and key combinations.
  Hover over a truncated change or conflict to read the full text.
  A missing reading or a conflicting value blocks confirmation. Cancel and
  refresh with ⌘R, or use **×** to drop just that edit. Back in the editor, ⌘Z restores it.
  A value already applied during an earlier attempt is safe to retry.
  The service checks the original assignments again,
  backs up pre-write data in the configuration folder's `backups/` and reads back the result.
  Tartarus key backups include the onboard profile and keymap numbers in the filename.
  After a failed write, review the draft against the latest reading before retrying.
  Do not disconnect the device while a write is in progress.

If macOS refuses to open a HID interface, the affected device's inspector links to
System Settings → Privacy & Security → Input Monitoring. You can review access for
Neuron there. When switching from an ad hoc build, quit the app, remove the old
entry if needed, then add the signed `target/release/Neuron.app` and enable it.
Restart Neuron after changing permissions. A receiver whose mouse
has not identified itself may be shown by USB port until a fresh scan reads its serial.

For diagnostics, launch the bundle executable from a terminal with `--diagnostics` to print
scan times, connection types, errors and counts. No diagnostics are printed by default.

### Tartarus V2 Pro lighting and controls

Select the **Tartarus V2 Pro** (USB `1532:02eb`) and click the sun or **Réglages → Éclairage**.
The editor uses the numbered keys on the keypad drawing. The colors are a **local preview**.
Opening, editing, saving and restoring this design never read or write lighting on the keypad.
The first pattern is an example, independent of the current onboard profile and keymap.

- Click a key. Choose **Fixe**, **Respiration** or **Spectre**, adjust brightness or turn the
  key off. For a single color, use the picker, a swatch or a six-digit RGB hex value.
- Copy all settings of that key to the same row, keys 9, 14, 15 and 16, or all 27 keys.
  **Annuler la copie** undoes the last copy while its result is intact, before saving.
  An invalid color blocks copying and saving. The status identifies the key to correct.
- Closing the window keeps the draft for the session. **Enregistrer sur ce Mac** saves one
  pattern per serial-confirmed keypad. **Restaurer** returns to that pattern. Before the
  first save, **Réinitialiser** returns to the example. In `--demo`, saves stay in memory.
  A concurrent change blocks saving. To discard your draft and reload a newer saved
  pattern, restore or reset, then close and reopen the editor. Invalid data stays protected.

**Éclairage global…** opens a separate review on an identified USB V2 Pro running firmware
1.02 with **profile 1 active**. The meaning of banks 2–4 has not been verified. Neuron
never switches profiles to enable lighting. Keep the profile and keymap unchanged while
applying an effect. Opening the review reads the active profile and keymap, the live backlight
and the stored profile lighting. Choose the selected key's enabled **Fixe** color or
**Spectre** for the entire keypad. Only **Appliquer sur tout le pavé** sends the effect.
The preview's per-key pattern and brightness stay local. The demo simulates both operations
in memory.

Neuron checks the serial, USB port, firmware, profile and keymap selectors, compares both
lighting banks with the review, saves the initial readings in `backups/tartarus-lighting-*.txt`
and checks again. It sends one live effect, then rereads both banks even if the acknowledgement
was lost. An unconfirmed write can still have changed the effect. Read again before retrying.
Unknown effects or inconsistent selectors block the change. To return to spectrum, select
**Spectre** in the review and confirm. There is no automatic restore or persistence guarantee.

On 2026-12-21, a USB probe on firmware 1.02, profile 1 and keymap 1 confirmed spectrum →
fixed `#FF0080` → spectrum by acknowledgement and readback. The numbered profile stayed on
spectrum and both brightness readings stayed at 255. This was a protocol check, without
visual confirmation. See [OpenRazer's V2 Pro work](https://github.com/openrazer/openrazer/pull/2980)
for the initial global effect and brightness LED identifiers.

| Area | Available in Neuron | Limits |
| --- | --- | --- |
| Profiles and keymaps | Four observed slots including hybrid storage, eight keymaps per slot, active selection and keymap indicator colors | The three status lights identify a keymap independently of key backlighting. |
| Keys | Standard and Hypershift assignments, drafts, review, backups and readback | Native edits require the active profile and matching keymap selectors. |
| Analog switches | **Lire les seuils** on an individual key, with the selected layer | Raw values only. Travel calibration, Rapid Trigger, Snap Tap and Snap Flex controls need separate evidence. |
| Thumbstick | [Local directions, monitoring, tuning and qualified onboard edits](#tartarus-v2-pro-stick) | Supported edits depend on the slot, keymap and mode. |
| Automation | [Device commands and local API](#tartarus-v2-pro-commands) | Device and selection checks still apply. |
| Lighting | Local per-key designs, global live fixed color and spectrum, brightness readings | No brightness writes, per-key device effects or idle control. |
| Polling | No keypad rate selector | The mouse polling control does not target this keypad. |

The [Razer guide](https://dl.razerzone.com/master-guides/RazerSynapse4/TARTARUSV2PRO-00000747-en.pdf#page=7)
describes the factory keymaps and [Synapse lighting options](https://dl.razerzone.com/master-guides/RazerSynapse4/TARTARUSV2PRO-00000747-en.pdf#page=21).
The movement group follows the four keys highlighted in the factory FPS preset, regardless
of custom bindings. The drawing does not establish LED addresses. Reports for the earlier
Tartarus V2, Tartarus Pro or Razer mice cannot establish those addresses on this model.

### Tartarus V2 Pro stick

The keypad has four onboard profiles. Each has up to eight keymaps (**Dispositions**).
A Neuron layer is a separate software mapping. Open **Disposition** above the stick or in
the keypad's **Réglages** to see the last reading, including the active profile, keymap,
indicator colors and detected stick mode. All three lights off means keymap 8 on firmware
1.02. In Synapse 4, the first slot in **On-board Memory** is hybrid storage for the last
profile used. The same profile can also occupy a numbered slot of its own. After reconnecting
on the Mac, open **Disposition**, click **Actualiser** and check **Profil actif** at the top.

To set all eight directions together, select a Neuron profile and layer, then open
**Disposition**. Click any arrow around the stick in **4 directions** or **8 directions**.
In **Analogique pur**, click **Directions**. Choose a keyboard position for each arrow
you want to change. **Modifier le brouillon** applies the group to the Neuron profile
as one undo step. Save with ⌘S. Escape cancels the group before you apply it.

These assignments work across the keypad's keymaps while Neuron routes that profile
and receives stick movement. Check **En direct** for movement if the keys stay silent.
The keypad decides which directions it sends. In **4 directions**, crossing a sector
boundary releases one direction and presses the next. Corner bindings stay saved but
inactive. In **8 directions**, a diagonal sends both adjacent directions and can trigger
its own action. Editing arrows leaves the onboard center click and mode unchanged.

In the **Neuron** view, click a corner around the stick to give that diagonal its own
action. With W on Up and D on Right, ↗ holds W and D together by default. Bind ↗ to E
and it holds E alone. Moving from Up to ↗ then releases W before pressing E. Moving
back to Up releases E and presses W again. The other three corners keep their own behavior.

Use **Combiner les deux directions** on the base layer to remove a diagonal override.
On a higher layer, choose **Combiner les deux directions** in the inspector or **Combiner**
in the directions panel to use that layer's two cardinal actions together. For example, leave
E on ↗ in Base and combine W and D on ↗ in Game. Changing Right to A in Game then makes
↗ hold W and A. Choose **Hériter** to get E back. Changes on Game leave Base intact.
**Désactiver** suppresses both actions in that sector. Save the Neuron profile as usual.
**Tester** lets you try a corner without sending keys to other apps.

Open **Régler dans Neuron** beside the stick or inside **Disposition**. These local settings
apply to all Neuron direction bindings for this keypad and its **active onboard profile**,
across keymaps and Neuron profiles. The panel shows the slot it will save, even when the
editor previews another slot. After switching on the keypad, refresh with ⌘R first.

Choose where the stick goes in **Régler dans Neuron**. The D-pad modes (**4 directions**
and **8 directions**) share an output and a local rotation. **Analogique pur** has its
own output and rotation. Each choice follows the active onboard slot. Changing it leaves
the keypad untouched.

- **Neuron** (default) reads the stick directly. Quit OpenJoystickDriver before
  starting Neuron routing. If needed, pause and resume routing to reopen USB.
- **Manette** leaves the XInput stick, D-pad and thumb click to OpenJoystickDriver.
  The other keypad buttons still use Neuron. Existing stick bindings stay saved.
- **Les deux** also uses Neuron's local stick actions. A game can receive both
  a controller movement and a key press. The rotation and dead zone below the
  selector apply only to Neuron. Connect just one Tartarus V2 Pro for this mode.

For either gamepad option, install
[OpenJoystickDriver 0.8.0](https://gitlab.com/xte/openjoystickdriver/OpenJoystickDriver/-/releases/0.8.0)
in Applications. Save the choice with the stick at rest, open OpenJoystickDriver
and check that it publishes the keypad as a gamepad. If it was already open but
could not claim the keypad, reopen it. Refresh Neuron with ⌘R. In **Les deux**,
give the active Neuron profile a stick binding and use **En direct** to check it.
If the connection drops, reopen OpenJoystickDriver and refresh again. Neuron
never starts or quits the driver. Pausing Neuron leaves the gamepad running.

In **Analogique pur**, move the pointer over **Essai à la souris** to try the draft settings. The distance from
the center simulates stick deflection. The center circle shows the activation threshold.
The arrows show how Neuron interprets each sector after the extra rotation. Turn the
pointer around the center to switch sectors. Once motion starts, it stops when deflection
falls below the release threshold, five percentage points below activation.
Leaving the circle resets the simulation. It sends no keys or device commands
and works while routing is paused. Use **En direct** to inspect actual hardware movement.

- **Diagonales** in analog mode controls which sectors the stick can reach. **Activées**
  (default) allows custom corners and combines the adjacent directions on unassigned ones.
  **Désactivées** picks one cardinal direction according to the stick angle.
  It keeps the corner bindings saved but inactive. Both options leave the keypad's input
  mode unchanged.
- **Rotation supplémentaire** turns the directions Neuron receives. With **Aucune**
  in pure analog mode, pushing toward the cable gives Up in **Par défaut** and Left
  in **Pivoté**. The mouse dial simulates the last known orientation. A local turn
  applies on top of it. If you previously compensated for an extra quarter turn,
  try **Aucune** first. Existing local settings are preserved.
- **Zone morte** in analog mode controls the deflection needed to start a direction. The default is 30%.
  Adjust it from 10% to 60% in steps of five percentage points. Raise it for drift or lower
  it for a lighter touch.

Use ↑/↓ to select a row and ←/→ to adjust it. **Enregistrer** or Return saves to
`settings.json` on this Mac. Escape cancels. **Par défaut** followed by **Enregistrer**
resets only the current family of settings (analog or D-pad) for this slot. Center the stick
to finish a held gesture before testing a change. These controls leave the click, Synapse
settings and controller output unchanged.

Choose **Comparer les profils** to read the stick settings of the occupied hardware slots.
The highlighted row identifies the active slot. Opening this panel never switches profiles.
Only **Analogique pur** uses **Affectation** (left or right controller stick) and **Orientation**
(default or rotated). A dash marks an inapplicable setting. An unknown value means the
reading was unavailable or unrecognized. A stored slot can report the last keymap selected
for editing, even if a different keymap is active. The comparison does not enumerate every keymap.

To edit the **onboard** settings, show the active profile and open **Disposition** on an
identified USB Tartarus V2 Pro running firmware 1.02. Make one change at a time.

- Click a keymap to preview its name, number and lights. The check mark stays on the
  current keymap until you confirm. Neuron reads the new keys and stick mode from
  the keypad after switching. Each native draft stays with its original keymap.
- On **hybrid slot 1**, choose **Analogique pur**, **4 directions** or **8 directions**.
  Only this slot was observed as a mode destination. Other profiles show the detected
  mode. Changing modes can affect movement and the center click. Neuron's own diagonal
  settings stay unchanged.
- In **8 directions** on hybrid slot 1, select **Clic du stick** to replace a single
  Standard key with another on the keypad. Choose a keyboard position and check the
  preview. This requires a recognized unmodified key, matching keymap selectors and
  a complete backup. A missing reading does not mean the click is disabled.
- In **Analogique pur**, choose **Stick gauche** or **Stick droit**, or preview
  **Par défaut** or **Pivoté**. The diagram shows the physical directions before
  Neuron's local rotation.

Check the device, active profile number, keymap and old and new values. Choose the
original option or **Annuler** to cancel. Escape closes the panel. Only **Écrire sur le pavé**
commits the change. Leave the keypad alone until the editor finishes reading it back.
Neuron never mirrors the change to a second slot.

The keypad can keep editing a different keymap from the one indicated by its lights.
If they differ, Neuron saves the original selector and live settings in a separate
`-context` backup and targets the active keymap before reading its actuation points.
If the mode changes during this step, refresh and check it before confirming again.
For native key assignments, Neuron blocks a save when these selectors disagree.
Select another keymap in Neuron and switch back there to realign them.

Before changing a setting, Neuron saves the current profile and keymap numbers, mode, applicable
analog settings, Standard and Hypershift key records and available actuation points in
a timestamped file under the configuration folder's `backups/`. To reverse an edit,
select the previous value and confirm again. After an uncertain result, refresh with
⌘R before deciding what to do. Neuron never retries the write automatically.

The [hardware checks](../../docs/layers.md#single-slot-checks-on-firmware-102) covered
slot 1, keymaps 2, 3 and 7. A separate [center click check](../../docs/layers.md#standard-center-click-on-firmware-102)
verified F9 → F10 → F9 on keymap 1. Orientation survived reconnection and differed between 2 and 3.
We verified mode changes by reading keymaps 2 and 7. Mode persistence after reconnecting
and the scope of side changes still need verification.

After a refresh Neuron uses the live analog assignment for both the XInput axes and click.
It keeps the historical right stick fallback when the side cannot be determined. The other
stick and triggers do not drive these bindings. If Synapse maps WASD to the same controller
axes as the physical stick, their XInput reports cannot distinguish the two sources.

If the middle round button beside the stick still has its original assignment, use it to
cycle keymaps. In **Disposition**, click **Actualiser** or press ⌘R to read the selected
keypad again without closing the panel. This requires an identified USB port. If the
button is unavailable, close the panel and press ⌘R for a full scan.

Neuron keeps a separate native draft for each profile and keymap. Return to that pair to
resume editing, or open **Brouillons natifs** to discard it from any keymap.
An inactive profile can show the active keymap's keys, so
native key editing requires an active profile and a known keymap. Leave both unchanged
during a save.

Open **Disposition → En direct** to check the physical stick on this keypad. Use a safe
test profile first. **Bindings remain active** while you watch. Routing must be running
with a stick binding in the active Neuron profile. The panel uses the existing reader
and never opens a second USB interface.

In D-pad modes, move the stick in a circle to check **Directions détectées**. The filled
arrow shows the current direction after local rotation. Outlines mark directions already
seen during this observation, including brief transitions between screen updates. A diagonal
counts as one sector in eight-way mode. Four-way mode shows only the cardinal directions
and the center. The keypad handles the threshold. Reopen the panel to start over. A direction
held when the panel opens counts immediately. Neuron keeps no sequence or timestamps.

In analog mode each row shows the last X and Y values for HID or XInput, rounded to whole
percentages after Neuron's rotation. Positive X points right and positive Y points up.
Only an unknown mode retains the earlier calibration that maps positive X to Up.
The bars show travel before the deadzone. Small movements can change the numbers while
the arrow stays blank. Neuron uses the distance from the center to engage a direction,
so two small axis values can cross the threshold together. The grid shows the resulting
direction. A dash means no active direction. A channel that has sent no motion also
shows zero on both axes. The panel updates at most about 30 times per second.

For an XInput click, press and release the stick once. The center lights while held, and **Appuis** and
**Relâchements** should each increase by one. The counters start at zero each time
the panel opens. A click already held at opening can add a release without a new press.
On interruption, close the panel and check the connection and active profile before
reopening it. Neuron does not save a history of these signals.

When the click arrives over XInput, choose **Affecter le clic dans Neuron**, assign a
key such as B, save the Neuron profile and activate it. The shortcut is hidden when
the keypad reports a plain keyboard key for the center click. Press and release the
physical stick in a blank document. **Tester** simulates the binding without checking
what the keypad sends.

If only the directions work, the keypad may be sending HID motion without the matching XInput
thumb button. In Synapse 4, back up the profile, select the intended profile and keymap,
then open **Personnaliser → Stick**. In directional mode, check whether the center action is
**Désactiver**. Try **Analogique pur** (leftmost icon) and sync the intended onboard slot.
Avoid resetting the entire profile, which also replaces custom key assignments. Reconnect
to the Mac, refresh and test again. The mode alone cannot identify the center assignment.
See the [read-only comparison](../../docs/layers.md#tartarus-v2-pro-stick-reports).

## Demo

```sh
cargo run -p neuron --release --locked -- --demo
```

Use `--defy` to open directly on the simulated Defy or `--collection` to try 15 simulated
device instances and 15 profiles. All three demo options skip device and configuration reads.
Each copy remembers its own selection and native layer. Edits are discarded on exit.
With `--demo`, open the simulated Tartarus V2 Pro and compare **Lire les seuils**
on both layers of key 23. Its three auxiliary buttons simulate missing readings.

## Try the demo workflow

1. Open **Gaming → Base**. In the first Basilisk profile the wheel click sends F13, mapped to R.
   Select profile 2 (⇧⌘P). **Suivant** also sends F13. Switch to **Hypershift** and the wheel click
   sends F14, mapped to M. Switch between **Basilisk** and **Neuron** to see the two results.
2. Select a control and **Capturer un raccourci**. Type a combination and choose **Appliquer**.
   Switch to the Defy and undo. The selection returns to the edited device, profile and layer.
3. Choose **Tester**, click the Basilisk trigger and select the Defy. WASD now produces arrow keys.
   **Relâcher** releases the simulated hold. **Fin du test** returns to the previous editing target.
   The simulation runs the shared Rust layer engine without sending events to the OS or devices.
4. Use **⌘D** to search devices, **⌘P** for profiles and **⌘L** for layers. The **Montage** demo
   profile has twelve layers. In menus, use ↑ or ↓ and Return. Escape cancels the selection.

In demo mode ⌘1, ⌘2 and ⌘3 open configuration, simulation and the in-memory module library.
In configuration the arrow keys cycle through inputs, Return opens the contextual menu and ⌘K opens
the key picker. On macOS, capture reads the physical position from the window’s key event.
Labels use US QWERTY positions. If macOS intercepts a shortcut before it reaches the window,
use the searchable key list to select a specific HID key.

## Verify

```sh
cargo fmt --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked --all-features
cargo run -p neuron --locked --features snapshots -- --demo --check-menu
NEURON_SNAPSHOTS="$PWD/target/views" cargo run -p neuron --locked --features snapshots -- --collection
```

The feature enables GPUI test support and the interaction tests. The menu check closes and reopens a
real window with a temporary catalogue and no input or device access. Add `--diagnostics` to the menu
check for a 15-second hidden-window interval for CPU and memory sampling. The last command opens a native
window, captures GPUI scenes at two widths without macOS window decorations, then exits.
Use `--keyboard-views` with the last command to capture the Air75 V2 diagram, VIA editor and French ISO diagram.
Use `--brightness-views` with the last command to capture the Basilisk and Naga settings, simulated lighting readings and local previews.
The snapshots and tests use simulated readings only. The normal build omits the capture routine.
