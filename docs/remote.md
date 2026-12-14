# Commands from other programs

Other programs on the Mac, such as a Stream Deck, can command the devices and Neuron. They send a request to a
local address, and Neuron carries the command out at once:

```text
http://127.0.0.1:47811/device/1532:00e8/profile/2
```

Neuron listens on `127.0.0.1` only, so no other computer can reach it. The address `http://127.0.0.1:47811/`
lists every command: Neuron's own, then those of each connected device, with its profiles and layers named
as in the app. Open it in a browser and copy an address from there.

## Stream Deck

Add a **Website** action ("Site Web" in French), paste the address, and tick **GET request in background**
("Demande GET en arrière-plan"). Nothing comes to the front, so the game keeps the focus. Without that option,
the Stream Deck opens the address in the browser.

Why an address rather than a `neuron://` link: opening a link brings the app that handles it to the front,
even a menu bar app that is already running, so the game would lose the focus for a moment. A browser game can
then release the captured mouse, and keys held in the game can drop.

The same addresses work from anything that can request a URL: `curl`, Shortcuts ("Get Contents of URL"),
Raycast, BetterTouchTool.

## Commands

After a safety stop, resume routing from Neuron and confirm the 15-second trial. A remote
`/resume` or `/toggle-pause` returns 503 when it cannot resume routing.

| Address                                | Command                                                                |
| -------------------------------------- | ---------------------------------------------------------------------- |
| `/pause`, `/resume`, `/toggle-pause`   | Pauses Neuron, resumes it, or switches between the two                 |
| `/profile/<id>`                        | Puts a profile in use, named by its file name (see `layers.md`)        |
| `/layer/<id>`                          | Puts a layer of the active profile in effect, as the popover does      |
| `/device/<id>/dpi/up`, `down`, `cycle` | Moves a Razer mouse through its DPI stages, over USB                   |
| `/device/<id>/profile/<n>`             | Puts profile `n` (from 1) of a Razer device in use, over Bluetooth too |
| `/device/<id>/layer/<n>`               | Moves a Dygma keyboard to its layer `n` (from 1)                       |
| `/device/<id>/layer/<n>/toggle`        | Turns a Dygma keyboard's layer `n` on or off                           |
| `/device/<id>/macro/<n>`               | Makes a Dygma keyboard play its macro `n` (from 1)                     |

A device is named as in `device` actions: a Razer device by its serial number (`razer:PM2414H26300793`), which the
page `/` shows, another one by its USB vendor and product ids (`35ef:0012`). A Razer device's ids name it too
(`1532:00e8`): the request goes to the device connected by them. Device commands are the `device` action's, except those that last while an input is held: a request is a press without a release.
They work while Neuron is paused; a layer of the active profile can only be put in effect while Neuron runs. A
Dygma keyboard's layers are numbered as in Bazecor, and only while the keyboard uses its own layers alone
(`keymap.onlyCustom`): with its built-in layers, the numbers would name others, so Neuron refuses.

Neuron answers `ok` with status 200, or says what went wrong:

| Status | Meaning                                                                                                |
| ------ | ------------------------------------------------------------------------------------------------------ |
| 400    | Not an HTTP/1 request, or one whose headers stop before their end                                      |
| 403    | A request Neuron does not take (see Safety)                                                            |
| 404    | An address Neuron does not know, or a Neuron profile or layer that does not exist                      |
| 405    | Anything but `GET`                                                                                     |
| 408    | Headers not received within 2 seconds                                                                  |
| 431    | Headers longer than 8 KiB                                                                              |
| 503    | The device or Neuron could not carry the command out, as for a device that is gone or has no such slot |

Neuron answers up to four requests at once, so one waiting for a slow device does not hold up the others; beyond,
it turns them away. A command for Neuron itself that is not taken within 5 seconds is given up, with 503, and
never carried out later.

## Safety

Requests sent by a web page are refused: any site could otherwise command the devices. So are those a browser
sends ahead of time, while its user types an address. Browsers say where a request comes from and why
(`Sec-Fetch-Site`, `Origin`, `Sec-Purpose`), and a site whose name leads to the Mac still names itself in
`Host`, which every request must give once, as `127.0.0.1:47811` or `localhost:47811`. Any of these headers given
twice is refused. An address typed in the browser's address bar is the user's and works. Programs running on the Mac can
send commands, as they could send keys.

Browsers older than 2023 (Safari before 16.4) do not say where a request comes from: with one of them, a web page
could send a command. The addresses carry no secret, so that they stay short and copyable.
